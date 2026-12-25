package pairing

import (
	"crypto/rand"
	"crypto/sha256"
	"encoding/base64"
	"errors"
	"time"
)

const (
	Host     = "host"
	Mobile   = "mobile"
	TTL      = 5 * time.Minute
	MaxPairs = 64
)

var (
	ErrAuth      = errors.New("unauthorized")
	ErrCode      = errors.New("invalid_code")
	ErrPair      = errors.New("invalid_pairing")
	ErrLimit     = errors.New("rate_limited")
	ErrForbidden = errors.New("forbidden")
	ErrConflict  = errors.New("device_conflict")
)

// These are relay credentials, not the keys used for endpoint authentication.
func Random(bytes int) string {
	b := make([]byte, bytes)
	rand.Read(b)
	return base64.RawURLEncoding.EncodeToString(b)
}

func Digest(secret string) []byte {
	sum := sha256.Sum256([]byte(secret))
	return sum[:]
}

type Device struct {
	ID, Role, Key, Name string
}

type Offer struct {
	PairingID string
	HostID    string
	Expires   int64
}

type Pair struct {
	ID               string
	Host, Mobile     Device
	HostOK, MobileOK bool
	Expires          int64
}

func (p Pair) Active() bool { return p.HostOK && p.MobileOK }

// Peer is called only after checking membership in the store.
func (p Pair) Peer(id string) Device {
	if id == p.Host.ID {
		return p.Mobile
	}
	return p.Host
}
