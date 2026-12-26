package splice

import (
	"context"
	"sync"
	"sync/atomic"

	"github.com/peno-app/peno/relay/internal/control"
	"github.com/peno-app/peno/relay/internal/pairing"
)

// Hub locks never cover SQLite or network I/O. Only authenticated, active
// pairings enter bound, so the data path needs no database lookup.
type hub struct {
	mu        sync.Mutex
	clients   map[string]*client
	dropped   atomic.Uint64
	overflows atomic.Uint64
}

type client struct {
	device pairing.Device
	ctx    context.Context
	cancel context.CancelFunc
	out    chan []byte
	bound  map[string]string // pairing id -> peer device id; protected by hub.mu
}

func (h *hub) enqueue(c *client, b []byte, droppable bool) bool {
	if c == nil || c.ctx.Err() != nil {
		return false
	}
	select {
	case c.out <- b:
		return true
	default:
		if droppable {
			h.dropped.Add(1)
			return true
		}
		h.overflows.Add(1)
		c.cancel() // Reliable traffic cannot be silently discarded. Force resync.
		return false
	}
}

func (h *hub) reply(c *client, r control.Response) { h.enqueue(c, r.Encode(), false) }

func (h *hub) attach(c *client, welcome control.Response) {
	h.mu.Lock()
	defer h.mu.Unlock()
	if old := h.clients[c.device.ID]; old != nil {
		h.detachLocked(old)
	}
	h.reply(c, welcome)
	h.clients[c.device.ID] = c
}

func (h *hub) detach(c *client) {
	h.mu.Lock()
	defer h.mu.Unlock()
	if h.clients[c.device.ID] == c {
		h.detachLocked(c)
	}
}

func (h *hub) detachLocked(c *client) {
	c.cancel()
	delete(h.clients, c.device.ID)
	for id, peer := range c.bound {
		if other := h.clients[peer]; other != nil && other.bound[id] == c.device.ID {
			h.reply(other, spliceStatus(id, false))
		}
	}
}

func spliceStatus(id string, online bool) control.Response {
	return control.Response{Type: "splice_status", Status: control.Status{PairingID: id}, Online: &online}
}

func (h *hub) bind(c *client, p pairing.Pair) {
	h.mu.Lock()
	defer h.mu.Unlock()
	peerID := p.Peer(c.device.ID).ID
	c.bound[p.ID] = peerID
	peer := h.clients[peerID]
	online := peer != nil && peer.ctx.Err() == nil && peer.bound[p.ID] == c.device.ID
	status := spliceStatus(p.ID, online)
	h.reply(c, status)
	if online {
		h.reply(peer, status)
	}
}

func (h *hub) online(p pairing.Pair) bool {
	h.mu.Lock()
	defer h.mu.Unlock()
	a, b := h.clients[p.Host.ID], h.clients[p.Mobile.ID]
	return a != nil && b != nil && a.ctx.Err() == nil && b.ctx.Err() == nil && a.bound[p.ID] == p.Mobile.ID && b.bound[p.ID] == p.Host.ID
}

func (h *hub) forward(c *client, r control.Request, raw []byte) error {
	h.mu.Lock()
	defer h.mu.Unlock()
	id := c.device.ID
	if h.clients[id] != c || c.ctx.Err() != nil {
		return pairing.ErrAuth
	}
	peerID, ok := c.bound[r.PairingID]
	if !ok {
		return pairing.ErrPair
	}
	peer := h.clients[peerID]
	// `data` frames carry Noise transport ciphertext. Dropping one frame breaks the
	// stream nonce for every later frame, so ignore `droppable` and force resync on overflow.
	if peer == nil || peer.bound[r.PairingID] != id || !h.enqueue(peer, raw, false) {
		return control.ErrOffline
	}
	return nil
}

func (h *hub) handshake(c *client, p pairing.Pair, raw []byte) error {
	h.mu.Lock()
	defer h.mu.Unlock()
	if h.clients[c.device.ID] != c || c.ctx.Err() != nil {
		return pairing.ErrAuth
	}
	peer := h.clients[p.Peer(c.device.ID).ID]
	if !h.enqueue(peer, raw, false) {
		return control.ErrOffline
	}
	return nil
}

func (h *hub) notify(p pairing.Pair, removed bool) {
	h.mu.Lock()
	defer h.mu.Unlock()
	for _, id := range []string{p.Host.ID, p.Mobile.ID} {
		if c := h.clients[id]; c != nil {
			if removed {
				delete(c.bound, p.ID)
				h.reply(c, control.Response{Type: "unpaired", Status: control.Status{PairingID: p.ID}})
			} else {
				h.reply(c, control.Response{Type: "pair_status", Status: control.PairStatus(p, id)})
			}
		}
	}
}
