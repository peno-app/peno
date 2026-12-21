package main

import (
	"net/http"
	"net/http/httptest"
	"net/netip"
	"os"
	"path/filepath"
	"testing"
)

func TestConfig(t *testing.T) {
	for _, path := range []string{"", "../../deploy/container.json", "../../deploy/relayd.example.json"} {
		if _, err := load(path); err != nil {
			t.Fatalf("%q: %v", path, err)
		}
	}
	path := filepath.Join(t.TempDir(), "test.json")
	for _, body := range []string{
		`{"listen":"0.0.0.0:8080"}`, `{"tls_key":"key"}`, `{"public_url":"ws://example.com/v1/ws"}`,
		`{"limits":{"frame_bytes":-1}}`, `{"limits":{"queue_depth":0}}`, `{"unknown":false}`, `{} {}`,
		`{"trusted_proxy":"127.0.0.1"}`, `{"trusted_proxy":"0.0.0.0/0"}`, `{"tls_cert":"c","tls_key":"k","trusted_proxy":"127.0.0.1/32"}`,
	} {
		if err := os.WriteFile(path, []byte(body), 0600); err != nil {
			t.Fatal(err)
		}
		if _, err := load(path); err == nil {
			t.Errorf("accepted %s", body)
		}
	}
}

func TestProxyTrust(t *testing.T) {
	handler := behindProxy(netip.MustParsePrefix("127.0.0.1/32"), http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.RemoteAddr != "[2001:db8::2]:4321" {
			t.Errorf("wrong remote address %q", r.RemoteAddr)
		}
		w.WriteHeader(204)
	}))
	for _, tc := range []struct {
		remote, ip, proto string
		status            int
	}{
		{"127.0.0.1:4321", "2001:db8::2", "https", 204},
		{"127.0.0.1:4321", "2001:db8::2", "http", 403},
		{"127.0.0.1:4321", "invalid", "https", 403},
		{"192.0.2.1:4321", "2001:db8::2", "https", 403},
	} {
		r := httptest.NewRequest("GET", "/v1/ws", nil)
		r.RemoteAddr = tc.remote
		r.Header.Set("X-Real-IP", tc.ip)
		r.Header.Set("X-Forwarded-Proto", tc.proto)
		w := httptest.NewRecorder()
		handler.ServeHTTP(w, r)
		if w.Code != tc.status {
			t.Errorf("%+v: %d", tc, w.Code)
		}
	}
}
