package control

import (
	"bytes"
	"encoding/base64"
	"encoding/json"
	"errors"
	"io"
	"strings"
	"unicode/utf8"

	"github.com/app-creation-team/native-agent-ide/relay/internal/pairing"
)

const Version = 1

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
	Code      string `json:"code,omitempty"`
	PairingID string `json:"pairing_id,omitempty"`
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
	if p.Active() {
		state = "active"
	}
	return Status{PairingID: p.ID, PeerID: peer.ID, PublicKey: peer.Key, State: state, Confirmed: &confirmed, ExpiresAt: p.Expires}
}

type Response struct {
	V    int    `json:"v"`
	Type string `json:"type"`
	Status
	DeviceID string    `json:"device_id,omitempty"`
	Role     string    `json:"role,omitempty"`
	Token    string    `json:"token,omitempty"`
	Push     *bool     `json:"push,omitempty"`
	Code     string    `json:"code,omitempty"`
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
	case ErrFrame, ErrVersion, ErrOffline, ErrPush, pairing.ErrAuth, pairing.ErrCode, pairing.ErrPair, pairing.ErrLimit, pairing.ErrForbidden:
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
		case "code":
			dest = &r.Code
		case "pairing_id":
			dest = &r.PairingID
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

func (r Request) valid(fields map[string]bool) bool {
	hasPair := fields["pairing_id"] && len(r.PairingID) > 0 && len(r.PairingID) <= 64
	switch r.Type {
	case "hello":
		if fields["device_id"] {
			return len(fields) == 2 && len(r.DeviceID) > 0 && len(r.DeviceID) <= 64 && len(r.Token) == 43
		}
		delete(fields, "name")
		if len(fields) != 2 || (r.Role != pairing.Host && r.Role != pairing.Mobile) || len(r.Name) > 64 || len(r.PublicKey) > 172 {
			return false
		}
		key, err := base64.RawURLEncoding.Strict().DecodeString(r.PublicKey)
		return err == nil && !strings.ContainsAny(r.PublicKey, "\r\n") && len(key) >= 32 && len(key) <= 128
	case "pair_list", "pair_register", "device_revoke":
		return len(fields) == 0
	case "pair_claim":
		return len(fields) == 1 && len(r.Code) > 0 && len(r.Code) <= 64
	case "pair_confirm", "splice", "unpair", "push_request":
		return len(fields) == 1 && hasPair
	case "push_register":
		return len(fields) == 1 && len(r.PushToken) > 0 && len(r.PushToken) <= 256
	case "data", "pair_handshake":
		if r.Type == "data" {
			delete(fields, "droppable")
		}
		if len(fields) != 2 || !hasPair || r.Payload == "" || len(r.Payload)%4 == 1 {
			return false
		}
		// Check the transport alphabet only. Do not decode endpoint ciphertext.
		for _, c := range r.Payload {
			if !(c >= 'a' && c <= 'z' || c >= 'A' && c <= 'Z' || c >= '0' && c <= '9' || c == '-' || c == '_') {
				return false
			}
		}
		return true
	}
	return false
}
