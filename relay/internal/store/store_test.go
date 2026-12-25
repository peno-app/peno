package store

import (
	"bytes"
	"path/filepath"
	"testing"
	"time"

	"github.com/peno-app/peno/relay/internal/pairing"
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

func register(t *testing.T, s *Store, role, id string) (pairing.Device, string) {
	t.Helper()
	d, token, err := s.Register(id, role, pairing.Random(32), "test")
	if err != nil {
		t.Fatal(err)
	}
	return d, token
}

func offer(t *testing.T, s *Store, host pairing.Device, id string, expires int64) string {
	t.Helper()
	code := pairing.Random(24)
	if _, err := s.OfferRegister(host, id, code, expires); err != nil {
		t.Fatal(err)
	}
	return code
}

func TestDeviceConflict(t *testing.T) {
	s := openTest(t, ":memory:")
	if _, _, err := s.Register("host_01", pairing.Host, pairing.Random(32), "one"); err != nil {
		t.Fatal(err)
	}
	if _, _, err := s.Register("host_01", pairing.Host, pairing.Random(32), "two"); err != pairing.ErrConflict {
		t.Fatalf("conflict: %v", err)
	}
}

func TestOfferAndClaimLifetime(t *testing.T) {
	s := openTest(t, ":memory:")
	now := time.Now()
	s.now = func() time.Time { return now }
	host, _ := register(t, s, pairing.Host, "host_01")
	phone, _ := register(t, s, pairing.Mobile, "mobile_01")
	if _, err := s.OfferRegister(phone, "pair_01", pairing.Random(24), now.Add(pairing.TTL).Unix()); err != pairing.ErrForbidden {
		t.Fatalf("mobile offer: %v", err)
	}
	expires := now.Add(pairing.TTL).Unix()
	code := offer(t, s, host, "pair_01", expires)
	if _, err := s.Claim(phone, "wrong_code_0123456789"); err != pairing.ErrCode {
		t.Fatalf("wrong code: %v", err)
	}
	p, err := s.Claim(phone, code)
	if err != nil {
		t.Fatal(err)
	}
	if p.ID != "pair_01" || p.Active() || p.Expires != now.Add(pairing.TTL).Unix() {
		t.Fatalf("claimed pair: %+v", p)
	}
	if _, err := s.Claim(phone, code); err != pairing.ErrCode {
		t.Fatalf("reused code: %v", err)
	}
	if _, err := s.OfferRegister(host, "pair_01", pairing.Random(24), expires); err != pairing.ErrPair {
		t.Fatalf("offer for live pairing: %v", err)
	}
	for range 2 {
		if p, err = s.Confirm(host.ID, p.ID); err != nil || p.Active() {
			t.Fatalf("single side activated: %v %v", p, err)
		}
	}
	if p, err = s.Confirm(phone.ID, p.ID); err != nil || !p.Active() || p.Expires != 0 {
		t.Fatalf("both confirmed: %v %v", p, err)
	}

	now = now.Add(time.Hour)
	other, _ := register(t, s, pairing.Mobile, "mobile_02")
	expiredCode := offer(t, s, host, "pair_02", now.Add(pairing.TTL).Unix())
	now = now.Add(pairing.TTL)
	if _, err := s.Claim(other, expiredCode); err != pairing.ErrCode {
		t.Fatalf("expired offer: %v", err)
	}
	fresh := offer(t, s, host, "pair_03", now.Add(pairing.TTL).Unix())
	p, err = s.Claim(other, fresh)
	if err != nil {
		t.Fatal(err)
	}
	now = now.Add(pairing.TTL)
	if _, err := s.Confirm(host.ID, p.ID); err != pairing.ErrPair {
		t.Fatalf("expired pending pairing: %v", err)
	}
}

func TestReplaceAndCancelOffer(t *testing.T) {
	s := openTest(t, ":memory:")
	now := time.Now()
	s.now = func() time.Time { return now }
	host, _ := register(t, s, pairing.Host, "host_01")
	phone, _ := register(t, s, pairing.Mobile, "mobile_01")
	expires := now.Add(pairing.TTL).Unix()
	old := offer(t, s, host, "pair_01", expires)
	replacement := offer(t, s, host, "pair_01", expires)
	if _, err := s.Claim(phone, old); err != pairing.ErrCode {
		t.Fatalf("replaced code: %v", err)
	}
	canceled, err := s.CancelOffer(phone.ID, "pair_01")
	if err != nil || canceled {
		t.Fatalf("mobile canceled offer: %v %v", canceled, err)
	}
	canceled, err = s.CancelOffer(host.ID, "pair_01")
	if err != nil || !canceled {
		t.Fatalf("cancel offer: %v %v", canceled, err)
	}
	if _, err := s.Claim(phone, replacement); err != pairing.ErrCode {
		t.Fatalf("canceled code: %v", err)
	}
}

func TestConcurrentClaimAndRevoke(t *testing.T) {
	path := filepath.Join(t.TempDir(), "relay.db")
	s := openTest(t, path)
	host, token := register(t, s, pairing.Host, "host_01")
	phone, _ := register(t, s, pairing.Mobile, "mobile_01")
	other, _ := register(t, s, pairing.Mobile, "mobile_02")
	code := offer(t, s, host, "pair_01", time.Now().Add(pairing.TTL).Unix())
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
	s.Close()
	s = openTest(t, path)
	if _, err = s.Authenticate(host.ID, token); err != nil {
		t.Fatal(err)
	}
	if p, err = s.Get(host.ID, p.ID); err != nil || p.Active() {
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
