package control

import (
	"sync"
	"time"
)

type Limits struct {
	MaxConnections int   `json:"max_connections"`
	PerIP          int   `json:"connections_per_ip"`
	Attempts       int   `json:"attempts_per_minute"`
	Queue          int   `json:"queue_depth"`
	FrameBytes     int64 `json:"frame_bytes"`
}

func Defaults() Limits {
	return Limits{MaxConnections: 1024, PerIP: 32, Attempts: 60, Queue: 32, FrameBytes: 256 << 10}
}

type source struct {
	active, attempts int
	start            time.Time
}

// Gate tracks sockets and expensive authentication/pairing operations per TCP source.
// Do not trust X-Forwarded-For from an arbitrary client.
type Gate struct {
	mu        sync.Mutex
	limits    Limits
	active    int
	byIP      map[string]*source
	lastSweep time.Time
}

func NewGate(l Limits) *Gate { return &Gate{limits: l, byIP: make(map[string]*source)} }

// Acquire also charges the handshake so churn cannot bypass the attempt budget.
func (g *Gate) Acquire(ip string, connect bool) bool {
	g.mu.Lock()
	defer g.mu.Unlock()
	now := time.Now()
	if now.Sub(g.lastSweep) >= time.Minute {
		for k, v := range g.byIP {
			if v.active == 0 && now.Sub(v.start) >= time.Minute {
				delete(g.byIP, k)
			}
		}
		g.lastSweep = now
	}
	v := g.byIP[ip]
	if v == nil {
		if len(g.byIP) >= g.limits.MaxConnections*16 {
			return false
		}
		v = &source{}
		g.byIP[ip] = v
	}
	if now.Sub(v.start) >= time.Minute {
		v.start = now
		v.attempts = 0
	}
	if v.attempts >= g.limits.Attempts {
		return false
	}
	v.attempts++
	if connect {
		if g.active >= g.limits.MaxConnections || v.active >= g.limits.PerIP {
			return false
		}
		v.active++
		g.active++
	}
	return true
}

func (g *Gate) Release(ip string) {
	g.mu.Lock()
	defer g.mu.Unlock()
	g.byIP[ip].active--
	g.active--
}
