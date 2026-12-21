package main

import (
	"context"
	"errors"
	"fmt"
	"io"
	"net"
	"net/http"
	"net/url"
	"os"
	"path/filepath"
	"syscall"
	"time"
)

func adminSocket(dir string) string { return filepath.Join(dir, "admin.sock") }

func listenAdmin(dir string) (net.Listener, error) {
	if err := os.MkdirAll(dir, 0700); err != nil {
		return nil, err
	}
	info, err := os.Lstat(dir)
	if err != nil {
		return nil, err
	}
	if !info.IsDir() || info.Mode().Perm()&0077 != 0 {
		return nil, errors.New("admin_dir must be a private directory (0700)")
	}
	path := adminSocket(dir)
	if info, err = os.Lstat(path); err == nil && info.Mode()&os.ModeSocket != 0 {
		// Only remove a stale socket, never a regular file or a live listener.
		conn, err := net.DialTimeout("unix", path, time.Second)
		if err == nil {
			conn.Close()
			return nil, errors.New("relay admin socket already in use")
		}
		if errors.Is(err, syscall.ECONNREFUSED) {
			if err := os.Remove(path); err != nil {
				return nil, err
			}
		}
	}
	ln, err := net.Listen("unix", path)
	if err != nil {
		return nil, err
	}
	if err = os.Chmod(path, 0600); err != nil {
		ln.Close()
		return nil, err
	}
	return ln, nil
}

func admin(dir string, args []string, out io.Writer) error {
	method, path := "GET", "/"+args[0]
	switch {
	case len(args) == 1 && (args[0] == "devices" || args[0] == "metrics"):
	case len(args) == 2 && args[0] == "revoke":
		method, path = "POST", "/revoke/"+url.PathEscape(args[1])
	default:
		return errors.New("usage: relayd [-config FILE] [devices | metrics | revoke DEVICE_ID]")
	}
	transport := &http.Transport{DialContext: func(ctx context.Context, _, _ string) (net.Conn, error) {
		return (&net.Dialer{}).DialContext(ctx, "unix", adminSocket(dir))
	}}
	defer transport.CloseIdleConnections()
	client := http.Client{Transport: transport, Timeout: 10 * time.Second}
	req, err := http.NewRequest(method, "http://local"+path, nil)
	if err != nil {
		return err
	}
	resp, err := client.Do(req)
	if err != nil {
		return err
	}
	defer resp.Body.Close()
	if resp.StatusCode != 200 {
		return fmt.Errorf("admin: %s", resp.Status)
	}
	_, err = io.Copy(out, resp.Body)
	return err
}
