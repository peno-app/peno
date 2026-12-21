package pairing

import (
	"crypto/rand"
	"crypto/sha256"
	"encoding/base64"
	"errors"
	"strings"
	"time"
)

const (
	Host        = "host"
	Mobile      = "mobile"
	TTL         = 5 * time.Minute
	MaxAttempts = 5
	MaxPairs    = 64
)

var (
	ErrAuth      = errors.New("unauthorized")
	ErrCode      = errors.New("invalid_code")
	ErrPair      = errors.New("invalid_pairing")
	ErrLimit     = errors.New("rate_limited")
	ErrForbidden = errors.New("forbidden")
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

// The public lookup handle permits per-code attempt limits without storing the secret.
func NewCode() string { return Random(12) + "." + Random(16) }

func Handle(code string) string {
	handle, _, _ := strings.Cut(code, ".")
	return handle
}

type Device struct {
	ID, Role, Key, Name string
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
