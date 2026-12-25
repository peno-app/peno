package splice

import (
	"context"
	"encoding/json"
	"net"
	"net/http"
	"strings"
	"sync"
	"time"

	"github.com/coder/websocket"

	"github.com/peno-app/peno/relay/internal/control"
	"github.com/peno-app/peno/relay/internal/pairing"
	"github.com/peno-app/peno/relay/internal/push"
	"github.com/peno-app/peno/relay/internal/store"
)

type Waker interface {
	Wake(context.Context, string) error
}

type Server struct {
	db     *store.Store
	push   Waker
	limits control.Limits
	gate   *control.Gate
	hub    hub
	// Serialize control-plane transitions (including auth and replacement) with
	// their routing updates. Data and external APNs calls never hold this lock.
	controlMu   sync.Mutex
	ctx         context.Context
	cancel      context.CancelFunc
	lifecycle   sync.Mutex
	connections sync.WaitGroup
}

func New(db *store.Store, limits control.Limits, waker Waker) *Server {
	ctx, cancel := context.WithCancel(context.Background())
	return &Server{db: db, push: waker, limits: limits, gate: control.NewGate(limits), hub: hub{clients: make(map[string]*client)}, ctx: ctx, cancel: cancel}
}

// HTTP shutdown does not close hijacked WebSockets.
func (s *Server) Close() {
	s.lifecycle.Lock()
	s.cancel()
	s.lifecycle.Unlock()
	s.connections.Wait()
}

func (s *Server) Handler() http.Handler {
	mux := http.NewServeMux()
	mux.HandleFunc("GET /healthz", func(w http.ResponseWriter, r *http.Request) {
		ctx, cancel := context.WithTimeout(r.Context(), 2*time.Second)
		defer cancel()
		if s.ctx.Err() != nil || s.db.Ping(ctx) != nil {
			http.Error(w, "unavailable", 503)
			return
		}
		w.Write([]byte("ok\n"))
	})
	mux.HandleFunc("GET /v2/ws", s.serve)
	return mux
}

// AdminHandler must only be mounted on the operator's private Unix socket.
func (s *Server) AdminHandler() http.Handler {
	mux := http.NewServeMux()
	mux.HandleFunc("GET /devices", func(w http.ResponseWriter, r *http.Request) {
		devices, err := s.db.Devices()
		if err != nil {
			http.Error(w, "database unavailable", 500)
			return
		}
		for _, d := range devices {
			json.NewEncoder(w).Encode(map[string]string{"device_id": d.ID, "role": d.Role, "name": d.Name})
		}
	})
	mux.HandleFunc("POST /revoke/{id}", func(w http.ResponseWriter, r *http.Request) {
		s.controlMu.Lock()
		defer s.controlMu.Unlock()
		if err := s.revoke(r.PathValue("id")); err != nil {
			if err == pairing.ErrAuth {
				http.Error(w, "unknown device", 404)
			} else {
				http.Error(w, "database unavailable", 500)
			}
			return
		}
		w.Write([]byte("revoked\n"))
	})
	mux.HandleFunc("GET /metrics", func(w http.ResponseWriter, r *http.Request) {
		s.hub.mu.Lock()
		connected := len(s.hub.clients)
		s.hub.mu.Unlock()
		json.NewEncoder(w).Encode(map[string]uint64{"connected": uint64(connected), "dropped": s.hub.dropped.Load(), "overflows": s.hub.overflows.Load()})
	})
	return mux
}

func (s *Server) serve(w http.ResponseWriter, r *http.Request) {
	ip, _, err := net.SplitHostPort(r.RemoteAddr)
	if err != nil || r.URL.RawQuery != "" {
		http.Error(w, "invalid connection", 400)
		return
	}
	if !s.gate.Acquire(ip, true) {
		http.Error(w, "capacity exceeded", 429)
		return
	}
	defer s.gate.Release(ip)
	s.lifecycle.Lock()
	if s.ctx.Err() != nil {
		s.lifecycle.Unlock()
		http.Error(w, "stopping", 503)
		return
	}
	s.connections.Add(1)
	s.lifecycle.Unlock()
	defer s.connections.Done()
	ws, err := websocket.Accept(w, r, nil)
	if err != nil {
		return
	}
	defer ws.CloseNow()
	ws.SetReadLimit(s.limits.FrameBytes)
	ctx, cancel := context.WithCancel(s.ctx)
	defer cancel()
	c := &client{ctx: ctx, cancel: cancel, out: make(chan []byte, s.limits.Queue), bound: make(map[string]string)}
	if err = s.hello(c, ws); err != nil {
		if ctx.Err() == nil {
			write(ctx, ws, control.Failure(err, "").Encode())
			ws.Close(websocket.StatusPolicyViolation, "hello rejected")
		}
		return
	}
	defer s.hub.detach(c)
	var wg sync.WaitGroup
	wg.Add(2)
	go func() { defer wg.Done(); defer cancel(); writeLoop(c, ws) }()
	go func() { defer wg.Done(); defer cancel(); heartbeat(ctx, ws) }()
	defer func() { cancel(); wg.Wait() }()
	for {
		kind, raw, err := ws.Read(ctx)
		if err != nil {
			return
		}
		if kind != websocket.MessageText {
			ws.Close(websocket.StatusUnsupportedData, "text required")
			return
		}
		req, err := control.Decode(raw)
		if err != nil || req.Type == "hello" {
			if err == nil {
				err = control.ErrFrame
			}
			write(ctx, ws, control.Failure(err, "").Encode())
			ws.Close(websocket.StatusPolicyViolation, "invalid frame")
			return
		}
		switch req.Type {
		case "data":
			err = s.hub.forward(c, req, raw)
		default:
			if !s.gate.Acquire(ip, false) {
				err = pairing.ErrLimit
			} else {
				err = s.dispatch(c, req, raw)
			}
		}
		if err != nil {
			s.hub.reply(c, control.Failure(err, req.PairingID))
		}
		if ctx.Err() != nil {
			return
		}
	}
}

func (s *Server) hello(c *client, ws *websocket.Conn) error {
	ctx, cancel := context.WithTimeout(c.ctx, 10*time.Second)
	defer cancel()
	kind, raw, err := ws.Read(ctx)
	if err != nil || kind != websocket.MessageText {
		return control.ErrFrame
	}
	r, err := control.Decode(raw)
	if err != nil {
		return err
	}
	if r.Type != "hello" {
		return control.ErrFrame
	}
	s.controlMu.Lock()
	defer s.controlMu.Unlock()
	var token string
	if r.Token != "" {
		c.device, err = s.db.Authenticate(r.DeviceID, r.Token)
	} else {
		c.device, token, err = s.db.Register(r.DeviceID, r.Role, r.PublicKey, r.Name)
	}
	if err != nil {
		return err
	}
	supported := s.push != nil
	s.hub.attach(c, control.Response{Type: "welcome", DeviceID: c.device.ID, Role: c.device.Role, Token: token, Push: &supported})
	return nil
}

func write(ctx context.Context, ws *websocket.Conn, raw []byte) error {
	ctx, cancel := context.WithTimeout(ctx, 10*time.Second)
	defer cancel()
	return ws.Write(ctx, websocket.MessageText, raw)
}

func writeLoop(c *client, ws *websocket.Conn) {
	for {
		select {
		case <-c.ctx.Done():
			return
		case raw := <-c.out:
			if c.ctx.Err() != nil || write(c.ctx, ws, raw) != nil {
				return
			}
		}
	}
}

func heartbeat(ctx context.Context, ws *websocket.Conn) {
	tick := time.NewTicker(30 * time.Second)
	defer tick.Stop()
	for {
		select {
		case <-ctx.Done():
			return
		case <-tick.C:
			ping, cancel := context.WithTimeout(ctx, 10*time.Second)
			err := ws.Ping(ping)
			cancel()
			if err != nil {
				return
			}
		}
	}
}

func (s *Server) dispatch(c *client, r control.Request, raw []byte) error {
	s.controlMu.Lock()
	if c.ctx.Err() != nil {
		s.controlMu.Unlock()
		return pairing.ErrAuth
	}
	if r.Type == "push_request" {
		token, err := s.preparePush(c, r.PairingID)
		s.controlMu.Unlock()
		if err != nil {
			return err
		}
		sent := token != ""
		if sent && s.push.Wake(c.ctx, token) != nil {
			return control.ErrPush
		}
		s.hub.reply(c, control.Response{Type: "push_result", Status: control.Status{PairingID: r.PairingID}, Sent: &sent})
		return nil
	}
	defer s.controlMu.Unlock()
	id := c.device.ID
	switch r.Type {
	case "offer_register":
		offer, err := s.db.OfferRegister(c.device, r.PairingID, r.Code, r.ExpiresAt)
		if err != nil {
			return err
		}
		s.hub.reply(c, control.Response{Type: "offer_registered", Status: control.Status{PairingID: offer.PairingID, ExpiresAt: offer.Expires}})
	case "pair_list":
		pairs, err := s.db.Pairs(id)
		if err != nil {
			return err
		}
		items := make([]control.Status, 0, len(pairs))
		for _, p := range pairs {
			items = append(items, control.PairStatus(p, id))
		}
		s.hub.reply(c, control.Response{Type: "pairs", Pairs: &items})
	case "pair_claim", "pair_confirm", "unpair":
		if r.Type == "unpair" && c.device.Role == pairing.Host {
			canceled, err := s.db.CancelOffer(id, r.PairingID)
			if err != nil {
				return err
			}
			if canceled {
				s.hub.reply(c, control.Response{Type: "unpaired", Status: control.Status{PairingID: r.PairingID}})
				return nil
			}
		}
		var p pairing.Pair
		var err error
		switch r.Type {
		case "pair_claim":
			p, err = s.db.Claim(c.device, r.Code)
		case "pair_confirm":
			p, err = s.db.Confirm(id, r.PairingID)
		case "unpair":
			p, err = s.db.Unpair(id, r.PairingID)
		}
		if err != nil {
			return err
		}
		s.hub.notify(p, r.Type == "unpair")
	case "pair_handshake", "splice":
		p, err := s.db.Get(id, r.PairingID)
		if err != nil {
			return err
		}
		if r.Type == "pair_handshake" {
			// Active pairings reuse this for post-reconnect endpoint handshakes.
			return s.hub.handshake(c, p, raw)
		}
		if !p.Active() {
			return pairing.ErrPair
		}
		s.hub.bind(c, p)
	case "device_revoke":
		return s.revoke(id)
	case "push_register":
		if s.push == nil {
			return control.ErrPush
		}
		if c.device.Role != pairing.Mobile {
			return pairing.ErrForbidden
		}
		if !push.ValidToken(r.PushToken) {
			return control.ErrFrame
		}
		if err := s.db.RegisterPush(id, strings.ToLower(r.PushToken)); err != nil {
			return control.ErrPush
		}
		s.hub.reply(c, control.Response{Type: "push_registered"})
	default:
		return control.ErrFrame
	}
	return nil
}

func (s *Server) preparePush(c *client, id string) (string, error) {
	if s.push == nil {
		return "", control.ErrPush
	}
	if c.device.Role != pairing.Host {
		return "", pairing.ErrForbidden
	}
	p, err := s.db.Get(c.device.ID, id)
	if err != nil {
		return "", err
	}
	if !p.Active() {
		return "", pairing.ErrPair
	}
	if s.hub.online(p) {
		return "", nil
	}
	return s.db.ReservePush(p.Mobile.ID)
}

func (s *Server) revoke(id string) error {
	pairs, err := s.db.Pairs(id)
	if err != nil {
		return err
	}
	if err = s.db.Revoke(id); err != nil {
		return err
	}
	s.hub.mu.Lock()
	if c := s.hub.clients[id]; c != nil {
		c.cancel()
		delete(s.hub.clients, id)
	}
	s.hub.mu.Unlock()
	for _, p := range pairs {
		s.hub.notify(p, true)
	}
	return nil
}
