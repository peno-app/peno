package main

import (
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net"
	"net/netip"
	"net/url"
	"os"

	"github.com/app-creation-team/native-agent-ide/relay/internal/control"
	"github.com/app-creation-team/native-agent-ide/relay/internal/push"
)

type config struct {
	Listen    string         `json:"listen"`
	PublicURL string         `json:"public_url"`
	Database  string         `json:"database"`
	AdminDir  string         `json:"admin_dir"`
	Cert      string         `json:"tls_cert"`
	Key       string         `json:"tls_key"`
	Proxy     string         `json:"trusted_proxy"`
	Limits    control.Limits `json:"limits"`
	APNs      *push.Config   `json:"apns"`
}

func load(path string) (config, error) {
	cfg := config{Listen: "127.0.0.1:8080", Database: "relay.db", AdminDir: ".relay-admin", Limits: control.Defaults()}
	if path != "" {
		f, err := os.Open(path)
		if err != nil {
			return cfg, err
		}
		defer f.Close()
		d := json.NewDecoder(f)
		d.DisallowUnknownFields()
		if err = d.Decode(&cfg); err != nil {
			return cfg, err
		}
		if d.Decode(new(any)) != io.EOF {
			return cfg, errors.New("unexpected trailing configuration")
		}
	}
	return cfg, cfg.validate()
}

func (c config) validate() error {
	host, _, err := net.SplitHostPort(c.Listen)
	if err != nil {
		return err
	}
	if c.Database == "" || c.AdminDir == "" {
		return errors.New("database and admin_dir are required")
	}
	if (c.Cert == "") != (c.Key == "") {
		return errors.New("tls_cert and tls_key must be set together")
	}
	if c.Proxy != "" {
		prefix, err := netip.ParsePrefix(c.Proxy)
		if err != nil {
			return fmt.Errorf("trusted_proxy: %w", err)
		}
		if prefix.Bits() == 0 {
			return errors.New("trusted_proxy cannot trust every address")
		}
		if c.Cert != "" {
			return errors.New("configure either TLS or a trusted TLS proxy")
		}
	}
	if c.Cert == "" && c.Proxy == "" && !net.ParseIP(host).IsLoopback() {
		return errors.New("non-loopback listen requires TLS or a trusted TLS proxy")
	}
	if c.PublicURL != "" {
		u, err := url.Parse(c.PublicURL)
		if err != nil || u.Scheme != "wss" || u.Hostname() == "" || u.Path != "/v1/ws" || u.User != nil || u.RawQuery != "" || u.Fragment != "" {
			return errors.New("public_url must be wss://<host>/v1/ws")
		}
	}
	l := c.Limits
	if l.MaxConnections < 1 || l.MaxConnections > 1000000 || l.PerIP < 1 || l.Attempts < 1 || l.Queue < 1 || l.Queue > 1024 || l.FrameBytes < 1024 || l.FrameBytes > 4<<20 {
		return errors.New("invalid connection, queue or frame limit")
	}
	return nil
}
