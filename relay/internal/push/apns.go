package push

import (
	"bytes"
	"context"
	"crypto/ecdsa"
	"crypto/elliptic"
	"crypto/rand"
	"crypto/sha256"
	"crypto/tls"
	"crypto/x509"
	"encoding/base64"
	"encoding/pem"
	"errors"
	"fmt"
	"net"
	"net/http"
	"os"
	"regexp"
	"strings"
	"sync"
	"time"
)

const (
	wakeTimeout = 10 * time.Second
	wakePayload = `{"aps":{"content-available":1}}`
)

var (
	appleID  = regexp.MustCompile(`^[A-Z0-9]{10}$`)
	topicID  = regexp.MustCompile(`^[A-Za-z0-9][A-Za-z0-9-]*(\.[A-Za-z0-9][A-Za-z0-9-]*)*$`)
	hexToken = regexp.MustCompile(`^[0-9a-fA-F]+$`)
)

// Config identifies one APNs app and its token-signing key.
type Config struct {
	TeamID  string `json:"team_id"`
	KeyID   string `json:"key_id"`
	Topic   string `json:"topic"`
	KeyFile string `json:"key_file"`
	Sandbox bool   `json:"sandbox"`
}

// Client shares its connection pool and provider token across concurrent wakes.
type Client struct {
	cfg       Config
	key       *ecdsa.PrivateKey
	transport http.RoundTripper

	mu       sync.Mutex
	jwt      string
	issuedAt int64
}

// New loads an Apple PKCS#8 .p8 key. Relays without credentials omit this client.
func New(cfg Config) (*Client, error) {
	if !appleID.MatchString(cfg.TeamID) || !appleID.MatchString(cfg.KeyID) {
		return nil, errors.New("apns: team_id and key_id must each be 10 uppercase letters or digits")
	}
	if len(cfg.Topic) > 255 || !topicID.MatchString(cfg.Topic) {
		return nil, errors.New("apns: invalid app bundle ID in topic")
	}
	data, err := os.ReadFile(cfg.KeyFile)
	if err != nil {
		return nil, errors.New("apns: cannot read key_file")
	}
	block, rest := pem.Decode(bytes.TrimSpace(data))
	if block == nil || block.Type != "PRIVATE KEY" || len(rest) != 0 {
		return nil, errors.New("apns: expected a single PKCS#8 PEM private key")
	}
	parsed, err := x509.ParsePKCS8PrivateKey(block.Bytes)
	key, ok := parsed.(*ecdsa.PrivateKey)
	if err != nil || !ok || key.Curve != elliptic.P256() {
		return nil, errors.New("apns: expected a P-256 signing key")
	}

	var protocols http.Protocols
	protocols.SetHTTP2(true)
	transport := &http.Transport{
		Protocols:           &protocols,
		DialContext:         (&net.Dialer{Timeout: wakeTimeout}).DialContext,
		TLSHandshakeTimeout: wakeTimeout,
		IdleConnTimeout:     90 * time.Second,
		TLSClientConfig: &tls.Config{
			MinVersion: tls.VersionTLS12,
			VerifyConnection: func(state tls.ConnectionState) error {
				if state.NegotiatedProtocol != "h2" {
					return errors.New("apns: HTTP/2 required")
				}
				return nil
			},
		},
	}
	return &Client{cfg: cfg, key: key, transport: transport}, nil
}

// ValidToken accepts 32–128 bytes encoded as contiguous hexadecimal pairs.
// APNs device tokens are variable length; bound the relay's input, not a fixed size.
func ValidToken(token string) bool {
	return len(token) >= 64 && len(token) <= 256 && len(token)%2 == 0 && hexToken.MatchString(token)
}

func (c *Client) providerToken() (string, error) {
	c.mu.Lock()
	defer c.mu.Unlock()

	// APNs rejects tokens older than one hour and throttles frequent rotation.
	now := time.Now().Unix()
	if c.jwt != "" && now >= c.issuedAt && now-c.issuedAt < 50*60 {
		return c.jwt, nil
	}
	header := fmt.Sprintf(`{"alg":"ES256","kid":%q}`, c.cfg.KeyID)
	claims := fmt.Sprintf(`{"iss":%q,"iat":%d}`, c.cfg.TeamID, now)
	encode := base64.RawURLEncoding.EncodeToString
	input := encode([]byte(header)) + "." + encode([]byte(claims))
	digest := sha256.Sum256([]byte(input))
	r, s, err := ecdsa.Sign(rand.Reader, c.key, digest[:])
	if err != nil {
		return "", errors.New("apns: cannot sign provider token")
	}
	// JOSE uses fixed-width R || S, not ASN.1 DER.
	var signature [64]byte
	r.FillBytes(signature[:32])
	s.FillBytes(signature[32:])
	c.jwt = input + "." + encode(signature[:])
	c.issuedAt = now
	return c.jwt, nil
}

// Wake sends only a silent background notification, never session or routing data.
func (c *Client) Wake(ctx context.Context, token string) error {
	if !ValidToken(token) {
		return errors.New("apns: invalid device token")
	}
	if err := ctx.Err(); err != nil {
		return err
	}
	ctx, cancel := context.WithTimeout(ctx, wakeTimeout)
	defer cancel()
	jwt, err := c.providerToken()
	if err != nil {
		return err
	}
	endpoint := "https://api.push.apple.com/3/device/"
	if c.cfg.Sandbox {
		endpoint = "https://api.sandbox.push.apple.com/3/device/"
	}
	req, err := http.NewRequestWithContext(ctx, http.MethodPost, endpoint+token, strings.NewReader(wakePayload))
	if err != nil {
		return errors.New("apns: cannot construct request")
	}
	req.Header.Set("Authorization", "bearer "+jwt)
	req.Header.Set("Content-Type", "application/json")
	req.Header.Set("apns-topic", c.cfg.Topic)
	req.Header.Set("apns-push-type", "background")
	req.Header.Set("apns-priority", "5")
	req.Header.Set("apns-expiration", "0")
	req.Header.Set("apns-collapse-id", "wake")

	// One exchange, no redirects. Transport errors can contain the device URL.
	res, err := c.transport.RoundTrip(req)
	if err != nil {
		if ctx.Err() != nil {
			return ctx.Err()
		}
		return errors.New("apns: request failed")
	}
	defer res.Body.Close()
	if res.StatusCode != http.StatusOK {
		return fmt.Errorf("apns: rejected wake (HTTP %d)", res.StatusCode)
	}
	return nil
}
