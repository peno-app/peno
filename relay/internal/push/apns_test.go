package push

import (
	"context"
	"crypto/ecdsa"
	"crypto/elliptic"
	"crypto/rand"
	"crypto/sha256"
	"crypto/x509"
	"encoding/base64"
	"encoding/json"
	"encoding/pem"
	"errors"
	"io"
	"math/big"
	"net/http"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"testing"
	"testing/synctest"
	"time"
)

var deviceToken = strings.Repeat("Aa01", 16)

type stubTransport func(*http.Request) (*http.Response, error)

func (s stubTransport) RoundTrip(req *http.Request) (*http.Response, error) {
	defer req.Body.Close()
	return s(req)
}

func testConfig(t *testing.T, curve elliptic.Curve) (Config, *ecdsa.PublicKey) {
	t.Helper()
	key, err := ecdsa.GenerateKey(curve, rand.Reader)
	if err != nil {
		t.Fatal(err)
	}
	der, err := x509.MarshalPKCS8PrivateKey(key)
	if err != nil {
		t.Fatal(err)
	}
	path := filepath.Join(t.TempDir(), "test.p8")
	data := pem.EncodeToMemory(&pem.Block{Type: "PRIVATE KEY", Bytes: der})
	if err := os.WriteFile(path, data, 0600); err != nil {
		t.Fatal(err)
	}
	return Config{TeamID: "TEAM123456", KeyID: "KEY1234567", Topic: "org.example.test-app", KeyFile: path}, &key.PublicKey
}

func TestInvalidConfig(t *testing.T) {
	cfg, _ := testConfig(t, elliptic.P256())
	wrongCurve, _ := testConfig(t, elliptic.P384())
	for _, change := range []func(*Config){
		func(c *Config) { c.TeamID = "" },
		func(c *Config) { c.KeyID = "key1234567" },
		func(c *Config) { c.Topic = "" },
		func(c *Config) { c.Topic = "org..app" },
		func(c *Config) { c.Topic = "org.app\r\nX: extra" },
		func(c *Config) { c.Topic = strings.Repeat("a", 256) },
		func(c *Config) { c.KeyFile = "" },
		func(c *Config) { c.KeyFile = wrongCurve.KeyFile },
	} {
		bad := cfg
		change(&bad)
		if _, err := New(bad); err == nil {
			t.Errorf("accepted invalid config: %+v", bad)
		}
	}
	if err := os.WriteFile(cfg.KeyFile, []byte("invalid-pem"), 0600); err != nil {
		t.Fatal(err)
	}
	if _, err := New(cfg); err == nil || strings.Contains(err.Error(), cfg.KeyFile) {
		t.Error("expected a redacted key error")
	}
}

func TestValidToken(t *testing.T) {
	for _, token := range []string{deviceToken, deviceToken + "ff", strings.Repeat("ff", 128)} {
		if !ValidToken(token) {
			t.Errorf("rejected %d-character hex token", len(token))
		}
	}
	for _, token := range []string{"", deviceToken[2:], deviceToken + "0", strings.Repeat("00", 129),
		deviceToken + "\r\n", deviceToken + "gg", "<" + deviceToken + ">", deviceToken + "/?"} {
		if ValidToken(token) {
			t.Errorf("accepted malformed token: %q", token)
		}
	}
}

func TestWake(t *testing.T) {
	cfg, pub := testConfig(t, elliptic.P256())
	for sandbox, host := range map[bool]string{false: "api.push.apple.com", true: "api.sandbox.push.apple.com"} {
		cfg.Sandbox = sandbox
		c, err := New(cfg)
		if err != nil {
			t.Fatal(err)
		}
		p := c.transport.(*http.Transport).Protocols
		if !p.HTTP2() || p.HTTP1() || p.UnencryptedHTTP2() {
			t.Error("expected HTTP/2 over TLS only")
		}
		start := time.Now().Unix()
		calls := 0
		c.transport = stubTransport(func(req *http.Request) (*http.Response, error) {
			calls++
			if req.Method != http.MethodPost || req.URL.String() != "https://"+host+"/3/device/"+deviceToken {
				t.Error("unexpected APNs endpoint or method")
			}
			body, err := io.ReadAll(req.Body)
			if err != nil || string(body) != `{"aps":{"content-available":1}}` {
				t.Error("expected only a silent wake payload")
			}
			for name, want := range map[string]string{
				"Content-Type": "application/json", "apns-topic": cfg.Topic, "apns-push-type": "background",
				"apns-priority": "5", "apns-expiration": "0", "apns-collapse-id": "wake",
			} {
				if req.Header.Get(name) != want {
					t.Errorf("incorrect %s header", name)
				}
			}
			jwt, ok := strings.CutPrefix(req.Header.Get("Authorization"), "bearer ")
			if !ok {
				t.Fatal("missing bearer token")
			}
			checkJWT(t, jwt, pub, cfg, start)
			return &http.Response{StatusCode: http.StatusOK, Body: http.NoBody}, nil
		})
		if err := c.Wake(t.Context(), deviceToken); err != nil || calls != 1 {
			t.Errorf("wake: %v, calls: %d", err, calls)
		}
	}
}

func checkJWT(t *testing.T, jwt string, pub *ecdsa.PublicKey, cfg Config, start int64) {
	t.Helper()
	parts := strings.Split(jwt, ".")
	if len(parts) != 3 {
		t.Fatal("malformed JWT")
	}
	decode := base64.RawURLEncoding.DecodeString
	header, err := decode(parts[0])
	var h struct{ Alg, Kid string }
	if err != nil || json.Unmarshal(header, &h) != nil || h.Alg != "ES256" || h.Kid != cfg.KeyID {
		t.Fatal("invalid JWT header")
	}
	claims, err := decode(parts[1])
	var payload struct {
		Iss string
		Iat int64
	}
	if err != nil || json.Unmarshal(claims, &payload) != nil || payload.Iss != cfg.TeamID || payload.Iat < start || payload.Iat > time.Now().Unix() {
		t.Fatal("invalid JWT claims")
	}
	sig, err := decode(parts[2])
	digest := sha256.Sum256([]byte(parts[0] + "." + parts[1]))
	if err != nil || len(sig) != 64 || !ecdsa.Verify(pub, digest[:], new(big.Int).SetBytes(sig[:32]), new(big.Int).SetBytes(sig[32:])) {
		t.Fatal("invalid ES256 signature")
	}
}

func TestConcurrentTokenReuseAndRefresh(t *testing.T) {
	cfg, _ := testConfig(t, elliptic.P256())
	c, err := New(cfg)
	if err != nil {
		t.Fatal(err)
	}
	synctest.Test(t, func(t *testing.T) {
		var wg sync.WaitGroup
		var tokens [16]string
		for i := range tokens {
			wg.Go(func() {
				token, err := c.providerToken()
				if err != nil {
					t.Error(err)
				}
				tokens[i] = token
			})
		}
		wg.Wait()
		for _, token := range tokens {
			if token == "" || token != tokens[0] {
				t.Fatal("concurrent sends did not share one JWT")
			}
		}
		time.Sleep(49 * time.Minute)
		if token, err := c.providerToken(); err != nil || token != tokens[0] {
			t.Fatal("rotated JWT too early")
		}
		time.Sleep(time.Minute)
		if token, err := c.providerToken(); err != nil || token == tokens[0] {
			t.Fatal("did not rotate JWT before expiry")
		}
	})
}

func TestWakeFailures(t *testing.T) {
	cfg, _ := testConfig(t, elliptic.P256())
	c, err := New(cfg)
	if err != nil {
		t.Fatal(err)
	}
	c.transport = stubTransport(func(*http.Request) (*http.Response, error) {
		t.Fatal("unexpected request")
		return nil, nil
	})
	if err := c.Wake(t.Context(), "invalid"); err == nil {
		t.Error("accepted invalid token")
	}
	ctx, cancel := context.WithCancel(t.Context())
	cancel()
	if err := c.Wake(ctx, deviceToken); !errors.Is(err, context.Canceled) {
		t.Errorf("canceled request: %v", err)
	}
	c.transport = stubTransport(func(req *http.Request) (*http.Response, error) {
		return nil, errors.New(req.URL.String() + req.Header.Get("Authorization"))
	})
	if err := c.Wake(t.Context(), deviceToken); err == nil || strings.Contains(err.Error(), deviceToken) || strings.Contains(err.Error(), c.jwt) {
		t.Error("missing or unsanitized transport error")
	}
	c.transport = stubTransport(func(*http.Request) (*http.Response, error) {
		return &http.Response{StatusCode: 410, Body: io.NopCloser(strings.NewReader(deviceToken))}, nil
	})
	if err := c.Wake(t.Context(), deviceToken); err == nil || !strings.Contains(err.Error(), "410") || strings.Contains(err.Error(), deviceToken) {
		t.Error("expected only HTTP status on rejection")
	}
	c.transport = stubTransport(func(req *http.Request) (*http.Response, error) {
		<-req.Context().Done()
		return nil, req.Context().Err()
	})
	synctest.Test(t, func(t *testing.T) {
		for _, timeout := range []time.Duration{time.Second, time.Minute} {
			ctx, cancel := context.WithTimeout(t.Context(), timeout)
			start := time.Now()
			err := c.Wake(ctx, deviceToken)
			cancel()
			if !errors.Is(err, context.DeadlineExceeded) || time.Since(start) != min(timeout, 10*time.Second) {
				t.Errorf("unexpected timeout: %v after %v", err, time.Since(start))
			}
		}
	})
}
