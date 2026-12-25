package control

import (
	"bytes"
	"encoding/base64"
	"encoding/json"
	"errors"
	"io"
	"strings"
	"unicode/utf8"

	"github.com/peno-app/peno/relay/internal/pairing"
)

const Version = 2

var (
	ErrFrame   = errors.New("bad_frame")
	ErrVersion = errors.New("unsupported_version")
	ErrOffline = errors.New("peer_offline")
	ErrPush    = errors.New("push_unavailable")
)

type Request struct {
	Type      string `json:"type"`
	Role      string `json:"role,omitempty"`
	PublicKey string `json:"public_key,omitempty"`
	Name      string `json:"name,omitempty"`
	DeviceID  string `json:"device_id,omitempty"`
	Token     string `json:"token,omitempty"`
	PairingID string `json:"pairing_id,omitempty"`
	Code      string `json:"code,omitempty"`
	ExpiresAt int64  `json:"expires_at,omitempty"`
	Payload   string `json:"payload,omitempty"`
	Droppable bool   `json:"droppable,omitempty"`
	PushToken string `json:"push_token,omitempty"`
}

type Status struct {
	PairingID string `json:"pairing_id,omitempty"`
	PeerID    string `json:"peer_id,omitempty"`
	PublicKey string `json:"public_key,omitempty"`
	State     string `json:"state,omitempty"`
	Confirmed *bool  `json:"confirmed,omitempty"`
	ExpiresAt int64  `json:"expires_at,omitempty"`
}

func PairStatus(p pairing.Pair, id string) Status {
	peer := p.Peer(id)
	confirmed := p.HostOK
	if id == p.Mobile.ID {
		confirmed = p.MobileOK
	}
	state := "pending"
	expires := p.Expires
	if p.Active() {
		state = "active"
		expires = 0
	}
	return Status{PairingID: p.ID, PeerID: peer.ID, PublicKey: peer.Key, State: state, Confirmed: &confirmed, ExpiresAt: expires}
}

type Response struct {
	V    int    `json:"v"`
	Type string `json:"type"`
	Status
	DeviceID string    `json:"device_id,omitempty"`
	Role     string    `json:"role,omitempty"`
	Token    string    `json:"token,omitempty"`
	Push     *bool     `json:"push,omitempty"`
	Pairs    *[]Status `json:"pairs,omitempty"`
	Online   *bool     `json:"online,omitempty"`
	Sent     *bool     `json:"sent,omitempty"`
	Error    string    `json:"error,omitempty"`
}

func (r Response) Encode() []byte {
	r.V = Version
	b, _ := json.Marshal(r) // Only strings, numbers and booleans.
	return b
}

func Failure(err error, id string) Response {
	code := "internal"
	switch err {
	case ErrFrame, ErrVersion, ErrOffline, ErrPush, pairing.ErrAuth, pairing.ErrCode, pairing.ErrPair, pairing.ErrLimit, pairing.ErrForbidden, pairing.ErrConflict:
		code = err.Error()
	}
	return Response{Type: "error", Error: code, Status: Status{PairingID: id}}
}

// Use exact, unique field names. In particular, a data envelope may be forwarded
// verbatim only if no second routing or reliability field can override the first.
func Decode(b []byte) (Request, error) {
	var r Request
	if !utf8.Valid(b) {
		return r, ErrFrame
	}
	dec := json.NewDecoder(bytes.NewReader(b))
	start, err := dec.Token()
	if err != nil || start != json.Delim('{') {
		return r, ErrFrame
	}
	fields := make(map[string]bool, 6)
	version := 0
	for dec.More() {
		key, err := dec.Token()
		k, ok := key.(string)
		if err != nil || !ok || fields[k] {
			return r, ErrFrame
		}
		fields[k] = true
		var dest any
		switch k {
		case "v":
			dest = &version
		case "type":
			dest = &r.Type
		case "role":
			dest = &r.Role
		case "public_key":
			dest = &r.PublicKey
		case "name":
			dest = &r.Name
		case "device_id":
			dest = &r.DeviceID
		case "token":
			dest = &r.Token
		case "pairing_id":
			dest = &r.PairingID
		case "code":
			dest = &r.Code
		case "expires_at":
			dest = &r.ExpiresAt
		case "payload":
			dest = &r.Payload
		case "droppable":
			dest = &r.Droppable
		case "push_token":
			dest = &r.PushToken
		default:
			return r, ErrFrame
		}
		var raw json.RawMessage
		if dec.Decode(&raw) != nil || bytes.Equal(raw, []byte("null")) || json.Unmarshal(raw, dest) != nil {
			return r, ErrFrame
		}
	}
	if end, err := dec.Token(); err != nil || end != json.Delim('}') {
		return r, ErrFrame
	}
	if _, err := dec.Token(); err != io.EOF || !fields["v"] {
		return r, ErrFrame
	}
	if version != Version {
		return r, ErrVersion
	}
	delete(fields, "v")
	delete(fields, "type")
	if !r.valid(fields) {
		return r, ErrFrame
	}
	return r, nil
}

func validID(s string) bool {
	return len(s) > 0 && len(s) <= 64 && strings.IndexFunc(s, func(r rune) bool {
		return !(r >= 'a' && r <= 'z' || r >= 'A' && r <= 'Z' || r >= '0' && r <= '9' || r == '-' || r == '_')
	}) < 0
}

func validCode(s string) bool {
	return len(s) >= 16 && len(s) <= 64 && validID(s)
}

func validKey(s string) bool {
	if len(s) != 43 || strings.ContainsAny(s, "\r\n") {
		return false
	}
	key, err := base64.RawURLEncoding.Strict().DecodeString(s)
	if err != nil || len(key) != 32 {
		return false
	}
	return base64.RawURLEncoding.EncodeToString(key) == s
}

func validToken(s string) bool {
	_, err := base64.RawURLEncoding.Strict().DecodeString(s)
	return err == nil && len(s) == 43
}

func validPushToken(s string) bool {
	if len(s) != 64 {
		return false
	}
	for _, c := range s {
		if !(c >= '0' && c <= '9' || c >= 'a' && c <= 'f' || c >= 'A' && c <= 'F') {
			return false
		}
	}
	return true
}

func validPayload(s string) bool {
	return s != "" && len(s)%4 != 1 && strings.IndexFunc(s, func(r rune) bool {
		return !(r >= 'a' && r <= 'z' || r >= 'A' && r <= 'Z' || r >= '0' && r <= '9' || r == '-' || r == '_')
	}) < 0
}

func (r Request) valid(fields map[string]bool) bool {
	hasPair := fields["pairing_id"] && validID(r.PairingID)
	switch r.Type {
	case "hello":
		if fields["token"] {
			return len(fields) == 2 && validID(r.DeviceID) && validToken(r.Token)
		}
		delete(fields, "name")
		return len(fields) == 3 && (r.Role == pairing.Host || r.Role == pairing.Mobile) &&
			validID(r.DeviceID) && len(r.Name) <= 64 && validKey(r.PublicKey)
	case "pair_list", "device_revoke":
		return len(fields) == 0
	case "offer_register":
		return len(fields) == 3 && validID(r.PairingID) && validCode(r.Code) && r.ExpiresAt > 0 &&
			fields["pairing_id"] && fields["code"] && fields["expires_at"]
	case "pair_claim":
		return len(fields) == 1 && fields["code"] && validCode(r.Code)
	case "pair_confirm", "splice", "unpair", "push_request":
		return len(fields) == 1 && hasPair
	case "push_register":
		return len(fields) == 1 && fields["push_token"] && validPushToken(r.PushToken)
	case "data", "pair_handshake":
		if r.Type == "data" {
			delete(fields, "droppable")
		}
		return len(fields) == 2 && hasPair && fields["payload"] && validPayload(r.Payload)
	}
	return false
}
