// Command relayd runs the peno blind WebSocket relay.
package main

import (
	"context"
	"crypto/tls"
	"errors"
	"flag"
	"fmt"
	"log"
	"net"
	"net/http"
	"net/netip"
	"os"
	"os/signal"
	"syscall"
	"time"

	"github.com/peno-app/peno/relay/internal/push"
	"github.com/peno-app/peno/relay/internal/splice"
	"github.com/peno-app/peno/relay/internal/store"
)

var version = "dev"

func main() {
	path := flag.String("config", "", "path to relay JSON config")
	showVersion := flag.Bool("version", false, "print version and exit")
	flag.Parse()
	if *showVersion {
		fmt.Println(version)
		return
	}
	cfg, err := load(*path)
	if err != nil {
		log.Fatal(err)
	}
	if flag.NArg() != 0 {
		if err = admin(cfg.AdminDir, flag.Args(), os.Stdout); err != nil {
			log.Fatal(err)
		}
		return
	}
	ctx, stop := signal.NotifyContext(context.Background(), os.Interrupt, syscall.SIGTERM)
	defer stop()
	if err = run(ctx, cfg); err != nil {
		log.Fatal(err)
	}
}

func run(ctx context.Context, cfg config) error {
	var waker splice.Waker
	if cfg.APNs != nil {
		client, err := push.New(*cfg.APNs)
		if err != nil {
			return err
		}
		waker = client
	}
	local, err := listenAdmin(cfg.AdminDir)
	if err != nil {
		return err
	}
	defer local.Close()
	db, err := store.Open(cfg.Database)
	if err != nil {
		return err
	}
	defer db.Close()
	ln, err := net.Listen("tcp", cfg.Listen)
	if err != nil {
		return err
	}
	defer ln.Close()
	s := splice.New(db, cfg.Limits, waker)
	defer s.Close()
	handler := s.Handler()
	if cfg.Proxy != "" {
		handler = behindProxy(netip.MustParsePrefix(cfg.Proxy), handler)
	}
	public := &http.Server{Handler: handler, ReadHeaderTimeout: 5 * time.Second, IdleTimeout: 60 * time.Second, MaxHeaderBytes: 16 << 10, TLSConfig: &tls.Config{MinVersion: tls.VersionTLS12}}
	private := &http.Server{Handler: s.AdminHandler(), ReadHeaderTimeout: 5 * time.Second, IdleTimeout: 10 * time.Second}
	done := make(chan error, 2)
	go func() { done <- private.Serve(local) }()
	go func() {
		if cfg.Cert != "" {
			done <- public.ServeTLS(ln, cfg.Cert, cfg.Key)
		} else {
			done <- public.Serve(ln)
		}
	}()
	log.Printf("relayd listening on %s (public_url=%q, tls=%t, push=%t)", ln.Addr(), cfg.PublicURL, cfg.Cert != "", waker != nil)
	select {
	case <-ctx.Done():
	case err = <-done:
		if errors.Is(err, http.ErrServerClosed) {
			err = nil
		}
	}
	shutdown, cancel := context.WithTimeout(context.Background(), 10*time.Second)
	defer cancel()
	if public.Shutdown(shutdown) != nil {
		public.Close()
	}
	if private.Shutdown(shutdown) != nil {
		private.Close()
	}
	return err
}

// The configured TLS terminator must overwrite both headers, never append.
func behindProxy(trusted netip.Prefix, next http.Handler) http.Handler {
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		peer, err := netip.ParseAddrPort(r.RemoteAddr)
		ip, ipErr := netip.ParseAddr(r.Header.Get("X-Real-IP"))
		if err != nil || !trusted.Contains(peer.Addr().Unmap()) || ipErr != nil || ip.Zone() != "" || r.Header.Get("X-Forwarded-Proto") != "https" {
			http.Error(w, "trusted TLS proxy required", http.StatusForbidden)
			return
		}
		r.RemoteAddr = netip.AddrPortFrom(ip.Unmap(), peer.Port()).String()
		next.ServeHTTP(w, r)
	})
}
