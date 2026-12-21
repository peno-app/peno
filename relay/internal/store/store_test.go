package store

import (
	"bytes"
	"path/filepath"
	"testing"
	"time"

	"github.com/app-creation-team/native-agent-ide/relay/internal/pairing"
)

func openTest(t *testing.T, path string) *Store {
	t.Helper()
	s, err := Open(path)
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { s.Close() })
	return s
}

func register(t *testing.T, s *Store, role string) (pairing.Device, string) {
	t.Helper()
	d, token, err := s.Register(role, pairing.Random(32), "test")
	if err != nil {
		t.Fatal(err)
	}
	return d, token
}

func TestCodeLifetime(t *testing.T) {
	s := openTest(t, ":memory:")
	now := time.Now()
	s.now = func() time.Time { return now }
	host, _ := register(t, s, pairing.Host)
	phone, _ := register(t, s, pairing.Mobile)
	if _, _, err := s.Issue(phone); err != pairing.ErrForbidden {
		t.Fatalf("mobile issue: %v", err)
	}
	issue := func() string {
		code, _, err := s.Issue(host)
		if err != nil {
			t.Fatal(err)
		}
		return code
	}
	bad := func(code string) {
		t.Helper()
		if _, err := s.Claim(phone, code); err != pairing.ErrCode {
			t.Fatalf("claim: %v", err)
		}
	}
	old := issue()
	code := issue()
	bad(old)
	for range pairing.MaxAttempts {
		bad(pairing.Handle(code) + ".wrong")
	}
	bad(code)
	code = issue()
	now = now.Add(pairing.TTL)
	bad(code)
	code = issue()
	p, err := s.Claim(phone, code)
	if err != nil {
		t.Fatal(err)
	}
	bad(code)
	now = now.Add(pairing.TTL)
	if _, err = s.Confirm(host.ID, p.ID); err != pairing.ErrPair {
		t.Fatalf("expired claim: %v", err)
	}
	if _, err = s.Claim(phone, issue()); err != nil {
		t.Fatal(err)
	}
}

func TestConcurrentClaimAndRevoke(t *testing.T) {
	path := filepath.Join(t.TempDir(), "relay.db")
	s := openTest(t, path)
	host, token := register(t, s, pairing.Host)
	phone, _ := register(t, s, pairing.Mobile)
	other, _ := register(t, s, pairing.Mobile)
	code, _, err := s.Issue(host)
	if err != nil {
		t.Fatal(err)
	}
	var hash []byte
	if err := s.db.QueryRow(`SELECT token_hash FROM devices WHERE id=?`, host.ID).Scan(&hash); err != nil || bytes.Equal(hash, []byte(token)) {
		t.Fatalf("bearer not hashed: %v", err)
	}
	results := make(chan error, 2)
	for _, d := range []pairing.Device{phone, other} {
		go func() { _, err := s.Claim(d, code); results <- err }()
	}
	a, b := <-results, <-results
	if !((a == nil && b == pairing.ErrCode) || (b == nil && a == pairing.ErrCode)) {
		t.Fatalf("claims: %v %v", a, b)
	}
	pairs, err := s.Pairs(host.ID)
	if err != nil || len(pairs) != 1 {
		t.Fatalf("pairs: %v %v", pairs, err)
	}
	p := pairs[0]
	for range 2 {
		if p, err = s.Confirm(host.ID, p.ID); err != nil || p.Active() {
			t.Fatalf("single side activated: %v %v", p, err)
		}
	}
	if p, err = s.Confirm(p.Mobile.ID, p.ID); err != nil || !p.Active() {
		t.Fatalf("both confirmed: %v %v", p, err)
	}
	s.Close()
	s = openTest(t, path)
	if _, err = s.Authenticate(host.ID, token); err != nil {
		t.Fatal(err)
	}
	if p, err = s.Get(host.ID, p.ID); err != nil || !p.Active() {
		t.Fatalf("restart: %v %v", p, err)
	}
	if err = s.Revoke(host.ID); err != nil {
		t.Fatal(err)
	}
	if _, err = s.Authenticate(host.ID, token); err != pairing.ErrAuth {
		t.Fatalf("revoked auth: %v", err)
	}
	if _, err = s.Get(p.Mobile.ID, p.ID); err != pairing.ErrPair {
		t.Fatalf("revoked pair: %v", err)
	}
}
