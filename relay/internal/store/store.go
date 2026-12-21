package store

import (
	"context"
	"crypto/subtle"
	"database/sql"
	_ "embed"
	"errors"
	"fmt"
	"os"
	"time"

	"github.com/app-creation-team/native-agent-ide/relay/internal/pairing"
	_ "modernc.org/sqlite"
)

//go:embed schema.sql
var schema string

type Store struct {
	db  *sql.DB
	now func() time.Time
}

func Open(path string) (*Store, error) {
	if path != ":memory:" {
		file, err := os.OpenFile(path, os.O_CREATE|os.O_RDWR, 0600)
		if err != nil {
			return nil, err
		}
		info, err := file.Stat()
		if closeErr := file.Close(); closeErr != nil {
			return nil, closeErr
		}
		if err != nil {
			return nil, err
		}
		if !info.Mode().IsRegular() || info.Mode().Perm()&0077 != 0 {
			return nil, errors.New("relay database must be a private regular file (0600)")
		}
	}
	db, err := sql.Open("sqlite", path)
	if err != nil {
		return nil, err
	}
	db.SetMaxOpenConns(1)
	s := &Store{db: db, now: time.Now}
	if err := s.init(); err != nil {
		db.Close()
		return nil, err
	}
	return s, nil
}

func (s *Store) init() error {
	if _, err := s.db.Exec(`PRAGMA foreign_keys = ON; PRAGMA busy_timeout = 3000;`); err != nil {
		return err
	}
	return s.transaction(func(tx *sql.Tx) error {
		var version int
		if err := tx.QueryRow(`PRAGMA user_version`).Scan(&version); err != nil {
			return err
		}
		switch version {
		case 0:
			_, err := tx.Exec(schema)
			return err
		case 1:
			return nil
		default:
			return fmt.Errorf("unsupported database version %d", version)
		}
	})
}

func (s *Store) Close() error                   { return s.db.Close() }
func (s *Store) Ping(ctx context.Context) error { return s.db.PingContext(ctx) }

func (s *Store) transaction(fn func(*sql.Tx) error) error {
	tx, err := s.db.Begin()
	if err != nil {
		return err
	}
	defer tx.Rollback()
	if err = fn(tx); err != nil {
		return err
	}
	return tx.Commit()
}

func (s *Store) Register(role, key, name string) (pairing.Device, string, error) {
	d := pairing.Device{ID: pairing.Random(16), Role: role, Key: key, Name: name}
	token := pairing.Random(32)
	_, err := s.db.Exec(`INSERT INTO devices(id,role,public_key,name,token_hash,created_at) VALUES(?,?,?,?,?,?)`,
		d.ID, d.Role, d.Key, d.Name, pairing.Digest(token), s.now().Unix())
	return d, token, err
}

func (s *Store) Authenticate(id, token string) (pairing.Device, error) {
	var d pairing.Device
	var hash []byte
	err := s.db.QueryRow(`SELECT id,role,public_key,name,token_hash FROM devices WHERE id=? AND revoked_at IS NULL`, id).
		Scan(&d.ID, &d.Role, &d.Key, &d.Name, &hash)
	if err != nil && !errors.Is(err, sql.ErrNoRows) {
		return d, err
	}
	if subtle.ConstantTimeCompare(hash, pairing.Digest(token)) != 1 {
		return pairing.Device{}, pairing.ErrAuth
	}
	return d, nil
}

func (s *Store) Devices() ([]pairing.Device, error) {
	rows, err := s.db.Query(`SELECT id,role,name FROM devices WHERE revoked_at IS NULL ORDER BY created_at,id`)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	var devices []pairing.Device
	for rows.Next() {
		var d pairing.Device
		if err := rows.Scan(&d.ID, &d.Role, &d.Name); err != nil {
			return nil, err
		}
		devices = append(devices, d)
	}
	return devices, rows.Err()
}

func (s *Store) Issue(d pairing.Device) (string, int64, error) {
	if d.Role != pairing.Host {
		return "", 0, pairing.ErrForbidden
	}
	code := pairing.NewCode()
	expires := s.now().Add(pairing.TTL).Unix()
	_, err := s.db.Exec(`INSERT INTO pairing_codes(handle,code_hash,host_id,expires_at) VALUES(?,?,?,?)
		ON CONFLICT(host_id) DO UPDATE SET handle=excluded.handle,code_hash=excluded.code_hash,
		expires_at=excluded.expires_at,attempts=0`, pairing.Handle(code), pairing.Digest(code), d.ID, expires)
	return code, expires, err
}

func (s *Store) Claim(d pairing.Device, code string) (pairing.Pair, error) {
	var p pairing.Pair
	if d.Role != pairing.Mobile {
		return p, pairing.ErrForbidden
	}
	err := s.transaction(func(tx *sql.Tx) error {
		now := s.now()
		handle := pairing.Handle(code)
		var hash []byte
		var host string
		err := tx.QueryRow(`SELECT host_id,code_hash FROM pairing_codes WHERE handle=? AND expires_at>? AND attempts<?`,
			handle, now.Unix(), pairing.MaxAttempts).Scan(&host, &hash)
		if errors.Is(err, sql.ErrNoRows) {
			return pairing.ErrCode
		}
		if err != nil {
			return err
		}
		if subtle.ConstantTimeCompare(hash, pairing.Digest(code)) != 1 {
			// Commit the attempt even though the caller gets an invalid-code error.
			_, err = tx.Exec(`UPDATE pairing_codes SET attempts=attempts+1 WHERE handle=?`, handle)
			return err
		}
		if _, err = tx.Exec(`DELETE FROM pairings WHERE expires_at<=?`, now.Unix()); err != nil {
			return err
		}
		var hosts, mobiles, duplicate int
		err = tx.QueryRow(`SELECT count(*) FILTER(WHERE host_id=?), count(*) FILTER(WHERE mobile_id=?),
			count(*) FILTER(WHERE host_id=? AND mobile_id=?) FROM pairings
			WHERE revoked_at IS NULL AND (host_id=? OR mobile_id=?)`, host, d.ID, host, d.ID, host, d.ID).Scan(&hosts, &mobiles, &duplicate)
		if err != nil {
			return err
		}
		if hosts >= pairing.MaxPairs || mobiles >= pairing.MaxPairs {
			return pairing.ErrLimit
		}
		if duplicate != 0 {
			return pairing.ErrPair
		}
		if _, err = tx.Exec(`DELETE FROM pairing_codes WHERE handle=?`, handle); err != nil {
			return err
		}
		id := pairing.Random(16)
		_, err = tx.Exec(`INSERT INTO pairings(id,host_id,mobile_id,created_at,expires_at) VALUES(?,?,?,?,?)`,
			id, host, d.ID, now.Unix(), now.Add(pairing.TTL).Unix())
		if err != nil {
			return err
		}
		p, err = getPair(tx, d.ID, id, now.Unix())
		return err
	})
	if err == nil && p.ID == "" {
		err = pairing.ErrCode
	}
	return p, err
}

const readPairs = `SELECT p.id,h.id,h.public_key,m.id,m.public_key,p.host_ok,p.mobile_ok,coalesce(p.expires_at,0)
	FROM pairings p JOIN devices h ON p.host_id=h.id JOIN devices m ON p.mobile_id=m.id
	WHERE (p.host_id=? OR p.mobile_id=?) AND p.revoked_at IS NULL AND (p.expires_at IS NULL OR p.expires_at>?)
	AND h.revoked_at IS NULL AND m.revoked_at IS NULL`

func scanPair(row interface{ Scan(...any) error }) (pairing.Pair, error) {
	var p pairing.Pair
	p.Host.Role, p.Mobile.Role = pairing.Host, pairing.Mobile
	err := row.Scan(&p.ID, &p.Host.ID, &p.Host.Key, &p.Mobile.ID, &p.Mobile.Key, &p.HostOK, &p.MobileOK, &p.Expires)
	if errors.Is(err, sql.ErrNoRows) {
		err = pairing.ErrPair
	}
	return p, err
}

type queryer interface{ QueryRow(string, ...any) *sql.Row }

func getPair(q queryer, device, id string, now int64) (pairing.Pair, error) {
	return scanPair(q.QueryRow(readPairs+` AND p.id=?`, device, device, now, id))
}

func (s *Store) Get(device, id string) (pairing.Pair, error) {
	return getPair(s.db, device, id, s.now().Unix())
}

func (s *Store) Pairs(device string) ([]pairing.Pair, error) {
	rows, err := s.db.Query(readPairs+` ORDER BY p.created_at,p.id`, device, device, s.now().Unix())
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	var pairs []pairing.Pair
	for rows.Next() {
		p, err := scanPair(rows)
		if err != nil {
			return nil, err
		}
		pairs = append(pairs, p)
	}
	return pairs, rows.Err()
}

func (s *Store) Confirm(device, id string) (pairing.Pair, error) {
	var p pairing.Pair
	err := s.transaction(func(tx *sql.Tx) error {
		now := s.now().Unix()
		var err error
		p, err = getPair(tx, device, id, now)
		if err != nil || p.Active() {
			return err
		}
		if device == p.Host.ID {
			p.HostOK = true
		} else {
			p.MobileOK = true
		}
		if p.Active() {
			p.Expires = 0
		}
		_, err = tx.Exec(`UPDATE pairings SET host_ok=?,mobile_ok=?,expires_at=nullif(?,0) WHERE id=?`, p.HostOK, p.MobileOK, p.Expires, id)
		return err
	})
	return p, err
}

func (s *Store) Unpair(device, id string) (pairing.Pair, error) {
	var p pairing.Pair
	err := s.transaction(func(tx *sql.Tx) error {
		now := s.now().Unix()
		var err error
		p, err = getPair(tx, device, id, now)
		if err != nil {
			return err
		}
		_, err = tx.Exec(`UPDATE pairings SET revoked_at=? WHERE id=?`, now, id)
		return err
	})
	return p, err
}

func (s *Store) Revoke(id string) error {
	return s.transaction(func(tx *sql.Tx) error {
		now := s.now().Unix()
		result, err := tx.Exec(`UPDATE devices SET revoked_at=? WHERE id=? AND revoked_at IS NULL`, now, id)
		if err != nil {
			return err
		}
		if n, _ := result.RowsAffected(); n == 0 {
			return pairing.ErrAuth
		}
		if _, err = tx.Exec(`UPDATE pairings SET revoked_at=? WHERE revoked_at IS NULL AND (host_id=? OR mobile_id=?)`, now, id, id); err != nil {
			return err
		}
		if _, err = tx.Exec(`DELETE FROM pairing_codes WHERE host_id=?`, id); err != nil {
			return err
		}
		_, err = tx.Exec(`DELETE FROM push_tokens WHERE device_id=?`, id)
		return err
	})
}

func (s *Store) RegisterPush(id, token string) error {
	_, err := s.db.Exec(`INSERT INTO push_tokens(device_id,token,updated_at) VALUES(?,?,?)
		ON CONFLICT(device_id) DO UPDATE SET token=excluded.token,updated_at=excluded.updated_at`, id, token, s.now().Unix())
	return err
}

// ReservePush coalesces wakes across all hosts paired to the same phone.
func (s *Store) ReservePush(id string) (string, error) {
	var token string
	now := s.now().Unix()
	err := s.db.QueryRow(`UPDATE push_tokens SET last_push=? WHERE device_id=? AND (last_push IS NULL OR last_push<=?) RETURNING token`, now, id, now-30).Scan(&token)
	if errors.Is(err, sql.ErrNoRows) {
		return "", nil
	}
	return token, err
}
