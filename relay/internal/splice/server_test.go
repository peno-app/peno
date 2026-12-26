package splice

import (
	"context"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
	"time"

	"github.com/coder/websocket"
	"github.com/coder/websocket/wsjson"

	"github.com/peno-app/peno/relay/internal/control"
	"github.com/peno-app/peno/relay/internal/pairing"
	"github.com/peno-app/peno/relay/internal/store"
)

type frame = map[string]any

type testRelay struct {
	t      *testing.T
	server *Server
	http   *httptest.Server
}

func setup(t *testing.T, waker Waker) *testRelay {
	t.Helper()
	db, err := store.Open(":memory:")
	if err != nil {
		t.Fatal(err)
	}
	s := New(db, control.Defaults(), waker)
	h := httptest.NewTLSServer(s.Handler())
	t.Cleanup(func() { s.Close(); h.Close(); db.Close() })
	return &testRelay{t, s, h}
}

type peer struct {
	t         *testing.T
	ws        *websocket.Conn
	id, token string
}

func (s *testRelay) dial() *peer {
	s.t.Helper()
	ctx, cancel := context.WithTimeout(s.t.Context(), 5*time.Second)
	defer cancel()
	ws, _, err := websocket.Dial(ctx, "wss"+strings.TrimPrefix(s.http.URL, "https")+"/v2/ws", &websocket.DialOptions{HTTPClient: s.http.Client()})
	if err != nil {
		s.t.Fatal(err)
	}
	s.t.Cleanup(func() { ws.CloseNow() })
	return &peer{t: s.t, ws: ws}
}

func (p *peer) send(kind string, fields ...any) {
	p.t.Helper()
	f := frame{"v": 2, "type": kind}
	for i := 0; i < len(fields); i += 2 {
		f[fields[i].(string)] = fields[i+1]
	}
	ctx, cancel := context.WithTimeout(p.t.Context(), 3*time.Second)
	defer cancel()
	if err := wsjson.Write(ctx, p.ws, f); err != nil {
		p.t.Fatal(err)
	}
}

func (p *peer) recv(kind string) frame {
	p.t.Helper()
	ctx, cancel := context.WithTimeout(p.t.Context(), 3*time.Second)
	defer cancel()
	var f frame
	if err := wsjson.Read(ctx, p.ws, &f); err != nil {
		p.t.Fatalf("want %s: %v", kind, err)
	}
	if f["type"] != kind || f["v"] != float64(2) {
		p.t.Fatalf("want %s, got %v", kind, f)
	}
	return f
}

func (p *peer) expectError(code string) {
	p.t.Helper()
	if got := p.recv("error")["error"]; got != code {
		p.t.Fatalf("want %s, got %v", code, got)
	}
}

func (s *testRelay) register(role string) *peer {
	s.t.Helper()
	p := s.dial()
	id := role + "_" + pairing.Random(9)
	p.send("hello", "role", role, "device_id", id, "public_key", pairing.Random(32))
	f := p.recv("welcome")
	p.id, p.token = f["device_id"].(string), f["token"].(string)
	if p.id != id || f["role"] != role || f["push"] != (s.server.push != nil) {
		s.t.Fatal("bad welcome")
	}
	return p
}

func offer(t *testing.T, h *peer) (string, string) {
	t.Helper()
	id := "pair_" + pairing.Random(9)
	code := pairing.Random(24)
	expires := time.Now().Add(pairing.TTL).Unix()
	h.send("offer_register", "pairing_id", id, "code", code, "expires_at", expires)
	f := h.recv("offer_registered")
	if f["pairing_id"] != id || f["expires_at"] != float64(expires) {
		t.Fatalf("bad offer: %v", f)
	}
	return id, code
}

func pair(t *testing.T, h, m *peer) string {
	t.Helper()
	id, code := offer(t, h)
	m.send("pair_claim", "code", code)
	status := h.recv("pair_status")
	if status["pairing_id"] != id || status["peer_id"] != m.id || status["state"] != "pending" || status["confirmed"] != false {
		t.Fatalf("bad pending status: %v", status)
	}
	if m.recv("pair_status")["peer_id"] != h.id {
		t.Fatal("wrong peer")
	}
	m.send("pair_claim", "code", code)
	m.expectError("invalid_code")
	m.send("pair_handshake", "pairing_id", id, "payload", "eA")
	if h.recv("pair_handshake")["payload"] != "eA" {
		t.Fatal("handshake changed")
	}
	h.send("pair_confirm", "pairing_id", id)
	if h.recv("pair_status")["confirmed"] != true || m.recv("pair_status")["confirmed"] != false {
		t.Fatal("confirmation state")
	}
	h.send("splice", "pairing_id", id)
	h.expectError("invalid_pairing")
	m.send("pair_confirm", "pairing_id", id)
	if h.recv("pair_status")["state"] != "active" || m.recv("pair_status")["state"] != "active" {
		t.Fatal("activation")
	}
	return id
}

func bind(t *testing.T, h, m *peer, id string) {
	t.Helper()
	h.send("splice", "pairing_id", id)
	if h.recv("splice_status")["online"] != false {
		t.Fatal("premature splice")
	}
	m.send("splice", "pairing_id", id)
	if m.recv("splice_status")["online"] != true || h.recv("splice_status")["online"] != true {
		t.Fatal("not online")
	}
}

func TestPairForwardReconnectAndUnpair(t *testing.T) {
	s := setup(t, nil)
	h, m, other := s.register("host"), s.register("mobile"), s.register("mobile")
	id := pair(t, h, m)
	bind(t, h, m, id)
	h.send("pair_handshake", "pairing_id", id, "payload", "eA")
	if m.recv("pair_handshake")["payload"] != "eA" {
		t.Fatal("active handshake changed")
	}
	for _, verb := range []string{"splice", "unpair", "pair_confirm"} {
		other.send(verb, "pairing_id", id)
		other.expectError("invalid_pairing")
	}
	other.send("data", "pairing_id", id, "payload", "AQ")
	other.expectError("invalid_pairing")
	h.send("push_request", "pairing_id", id)
	h.expectError("push_unavailable")
	for _, direction := range [][2]*peer{{m, h}, {h, m}} {
		payload := pairing.Random(1024)
		direction[0].send("data", "pairing_id", id, "payload", payload)
		if got := direction[1].recv("data"); got["payload"] != payload || got["pairing_id"] != id {
			t.Fatal("changed data")
		}
	}
	m.ws.CloseNow()
	if h.recv("splice_status")["online"] != false {
		t.Fatal("missing disconnect")
	}
	h.send("data", "pairing_id", id, "payload", "AQ")
	h.expectError("peer_offline")
	resumed := s.dial()
	resumed.send("hello", "device_id", m.id, "token", m.token)
	if f := resumed.recv("welcome"); f["token"] != nil || f["device_id"] != m.id {
		t.Fatal("bad resume")
	}
	resumed.send("pair_list")
	if pairs := resumed.recv("pairs")["pairs"].([]any); len(pairs) != 1 || pairs[0].(frame)["pairing_id"] != id {
		t.Fatal("missing active pairing")
	}
	resumed.send("splice", "pairing_id", id)
	resumed.recv("splice_status")
	h.recv("splice_status")
	resumed.send("data", "pairing_id", id, "payload", "AQ")
	h.recv("data")
	h.send("unpair", "pairing_id", id)
	h.recv("unpaired")
	resumed.recv("unpaired")
	resumed.send("data", "pairing_id", id, "payload", "AQ")
	resumed.expectError("invalid_pairing")
}

func TestCancelOffer(t *testing.T) {
	s := setup(t, nil)
	h, m := s.register("host"), s.register("mobile")
	id, code := offer(t, h)
	h.send("unpair", "pairing_id", id)
	if got := h.recv("unpaired")["pairing_id"]; got != id {
		t.Fatalf("wrong canceled offer: %v", got)
	}
	m.send("pair_claim", "code", code)
	m.expectError("invalid_code")
}

func TestMultipleRoutesAndSocketReplacement(t *testing.T) {
	s := setup(t, nil)
	h, first, second := s.register("host"), s.register("mobile"), s.register("mobile")
	one := pair(t, h, first)
	bind(t, h, first, one)
	two := pair(t, h, second)
	bind(t, h, second, two)
	h.send("data", "pairing_id", one, "payload", "YQ")
	h.send("data", "pairing_id", two, "payload", "Yg")
	if first.recv("data")["payload"] != "YQ" || second.recv("data")["payload"] != "Yg" {
		t.Fatal("data crossed pairings")
	}
	first.send("data", "pairing_id", two, "payload", "YQ")
	first.expectError("invalid_pairing")

	// A bad token must not disconnect the original socket. A valid replacement
	// forces re-splicing only the affected pairing, leaving the other intact.
	wrong := s.dial()
	wrong.send("hello", "device_id", first.id, "token", pairing.Random(32))
	wrong.expectError("unauthorized")
	first.send("data", "pairing_id", one, "payload", "YQ")
	h.recv("data")
	replacement := s.dial()
	replacement.send("hello", "device_id", first.id, "token", first.token)
	replacement.recv("welcome")
	if status := h.recv("splice_status"); status["pairing_id"] != one || status["online"] != false {
		t.Fatal("replacement did not take down the right splice")
	}
	replacement.send("data", "pairing_id", one, "payload", "YQ")
	replacement.expectError("invalid_pairing")
	replacement.send("splice", "pairing_id", one)
	replacement.recv("splice_status")
	h.recv("splice_status")
	replacement.send("device_revoke")
	if h.recv("unpaired")["pairing_id"] != one {
		t.Fatal("wrong pairing revoked")
	}
	second.send("data", "pairing_id", two, "payload", "Yg")
	if h.recv("data")["pairing_id"] != two {
		t.Fatal("unrelated splice interrupted")
	}
}

func TestVersionConflictAndRevoke(t *testing.T) {
	s := setup(t, nil)
	bad := s.dial()
	if err := wsjson.Write(t.Context(), bad.ws, frame{"v": 1, "type": "hello"}); err != nil {
		t.Fatal(err)
	}
	bad.expectError("unsupported_version")
	h, m := s.register("host"), s.register("mobile")
	conflict := s.dial()
	conflict.send("hello", "role", "host", "device_id", h.id, "public_key", pairing.Random(32))
	conflict.expectError("device_conflict")
	id := pair(t, h, m)
	bind(t, h, m, id)
	w := httptest.NewRecorder()
	s.server.AdminHandler().ServeHTTP(w, httptest.NewRequest("POST", "/revoke/"+m.id, nil))
	if w.Code != 200 {
		t.Fatal(w.Code)
	}
	h.recv("unpaired")
	h.send("data", "pairing_id", id, "payload", "AQ")
	h.expectError("invalid_pairing")
	bad = s.dial()
	bad.send("hello", "device_id", m.id, "token", m.token)
	bad.expectError("unauthorized")
	w = httptest.NewRecorder()
	s.server.Handler().ServeHTTP(w, httptest.NewRequest(http.MethodGet, "/v2/ws", nil))
	if w.Code == 404 {
		t.Fatal("websocket endpoint not routed")
	}
	w = httptest.NewRecorder()
	s.server.Handler().ServeHTTP(w, httptest.NewRequest(http.MethodGet, "/devices", nil))
	if w.Code != 404 {
		t.Fatal("admin endpoint accessible publicly")
	}
}

type wakes chan string

func (w wakes) Wake(_ context.Context, token string) error { w <- token; return nil }

func TestPushOnlyOfflineAndCoalesced(t *testing.T) {
	calls := make(wakes, 4)
	s := setup(t, calls)
	h, m := s.register("host"), s.register("mobile")
	id := pair(t, h, m)
	bind(t, h, m, id)
	token := strings.Repeat("ab", 32)
	m.send("push_register", "push_token", token)
	m.recv("push_registered")
	check := func(sent bool) {
		t.Helper()
		h.send("push_request", "pairing_id", id)
		if h.recv("push_result")["sent"] != sent {
			t.Fatalf("expected sent=%v", sent)
		}
	}
	check(false)
	m.ws.CloseNow()
	h.recv("splice_status")
	check(true)
	check(false)
	if len(calls) != 1 || <-calls != token {
		t.Fatal("wake not coalesced")
	}
}

func TestBackpressure(t *testing.T) {
	ctx, cancel := context.WithCancel(t.Context())
	defer cancel()
	c := &client{ctx: ctx, cancel: cancel, out: make(chan []byte, 1)}
	h := hub{}
	if !h.enqueue(c, []byte("first"), false) || !h.enqueue(c, []byte("delta"), true) || ctx.Err() != nil {
		t.Fatal("droppable overflow disconnected")
	}
	if h.enqueue(c, []byte("reliable"), false) || ctx.Err() == nil {
		t.Fatal("reliable overflow did not disconnect")
	}
	if string(<-c.out) != "first" || h.dropped.Load() != 1 || h.overflows.Load() != 1 {
		t.Fatal("queue metrics")
	}
}

func TestForwardNeverSilentlyDropsDroppableData(t *testing.T) {
	newClient := func(capacity int) *client {
		ctx, cancel := context.WithCancel(context.Background())
		return &client{ctx: ctx, cancel: cancel, out: make(chan []byte, capacity), bound: map[string]string{}}
	}
	h := hub{clients: map[string]*client{}}
	sender := newClient(4)
	peer := newClient(1)
	sender.device.ID, peer.device.ID = "host_1", "mobile_1"
	sender.bound["pair_1"] = "mobile_1"
	peer.bound["pair_1"] = "host_1"
	h.clients["host_1"] = sender
	h.clients["mobile_1"] = peer
	peer.out <- []byte("queued")

	raw := []byte(`{"v":2,"type":"data","pairing_id":"pair_1","payload":"YQ","droppable":true}`)
	err := h.forward(sender, control.Request{Type: "data", PairingID: "pair_1", Droppable: true}, raw)
	if err == nil || peer.ctx.Err() == nil {
		t.Fatalf("droppable data overflow must disconnect slow peer instead of silently dropping ciphertext: err=%v peerCtxErr=%v", err, peer.ctx.Err())
	}
	if h.dropped.Load() != 0 {
		t.Fatalf("session data frame counted as silently dropped: %d", h.dropped.Load())
	}
	if string(<-peer.out) != "queued" {
		t.Fatal("already queued frame was disturbed")
	}

	// When the peer queue has room, forwarding delivers the payload unchanged and keeps the link open.
	peer2 := newClient(4)
	peer2.device.ID = "mobile_2"
	sender.bound["pair_2"] = "mobile_2"
	peer2.bound["pair_2"] = "host_1"
	h.clients["mobile_2"] = peer2
	if err := h.forward(sender, control.Request{Type: "data", PairingID: "pair_2", Droppable: true}, raw); err != nil {
		t.Fatalf("healthy peer forward failed: %v", err)
	}
	if string(<-peer2.out) != string(raw) || peer2.ctx.Err() != nil {
		t.Fatal("forwarded frame was not delivered intact")
	}
}

func TestOversizeAndMalformed(t *testing.T) {
	s := setup(t, nil)
	p := s.register("mobile")
	p.send("pair_list", "extra", "bad")
	p.expectError("bad_frame")
	p = s.register("host")
	raw, _ := json.Marshal(frame{"v": 2, "type": "data", "pairing_id": "a", "payload": strings.Repeat("x", 256<<10)})
	ctx, cancel := context.WithTimeout(t.Context(), 3*time.Second)
	defer cancel()
	if err := p.ws.Write(ctx, websocket.MessageText, raw); err != nil {
		t.Fatal(err)
	}
	_, _, err := p.ws.Read(ctx)
	if websocket.CloseStatus(err) != websocket.StatusMessageTooBig {
		t.Fatalf("want 1009, got %v", err)
	}
}
