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

	"github.com/peno-app/peno/relay/internal/pairing"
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
		case 2:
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

func (s *Store) Register(id, role, key, name string) (pairing.Device, string, error) {
	d := pairing.Device{ID: id, Role: role, Key: key, Name: name}
	exists, err := s.exists(id)
	if err != nil {
		return pairing.Device{}, "", err
	}
	if exists {
		return pairing.Device{}, "", pairing.ErrConflict
	}
	token := pairing.Random(32)
	_, err = s.db.Exec(`INSERT INTO devices(id,role,public_key,name,token_hash,created_at) VALUES(?,?,?,?,?,?)`,
		d.ID, d.Role, d.Key, d.Name, pairing.Digest(token), s.now().Unix())
	if err != nil {
		return pairing.Device{}, "", err
	}
	return d, token, err
}

func (s *Store) exists(id string) (bool, error) {
	var found int
	err := s.db.QueryRow(`SELECT 1 FROM devices WHERE id=?`, id).Scan(&found)
	if errors.Is(err, sql.ErrNoRows) {
		return false, nil
	}
	return err == nil, err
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

func (s *Store) OfferRegister(d pairing.Device, pairingID, code string, expiresAt int64) (pairing.Offer, error) {
	o := pairing.Offer{PairingID: pairingID, HostID: d.ID, Expires: expiresAt}
	if d.Role != pairing.Host {
		return o, pairing.ErrForbidden
	}
	err := s.transaction(func(tx *sql.Tx) error {
		now := s.now().Unix()
		if _, err := tx.Exec(`DELETE FROM offers WHERE expires_at<=?`, now); err != nil {
			return err
		}
		var live int
		if err := tx.QueryRow(`SELECT count(*) FROM pairings WHERE id=? AND revoked_at IS NULL AND (expires_at IS NULL OR expires_at>?)`, pairingID, now).Scan(&live); err != nil {
			return err
		}
		if live != 0 {
			return pairing.ErrPair
		}
		var owner string
		err := tx.QueryRow(`SELECT host_id FROM offers WHERE pairing_id=?`, pairingID).Scan(&owner)
		if err == nil {
			if owner != d.ID {
				return pairing.ErrPair
			}
			if _, err = tx.Exec(`DELETE FROM offers WHERE pairing_id=?`, pairingID); err != nil {
				return err
			}
		} else if !errors.Is(err, sql.ErrNoRows) {
			return err
		}
		if _, err = tx.Exec(`INSERT INTO offers(pairing_id,code_hash,host_id,expires_at) VALUES(?,?,?,?)`,
			pairingID, pairing.Digest(code), d.ID, expiresAt); err != nil {
			return pairing.ErrPair
		}
		return nil
	})
	return o, err
}

func (s *Store) CancelOffer(hostID, pairingID string) (bool, error) {
	result, err := s.db.Exec(`DELETE FROM offers WHERE pairing_id=? AND host_id=?`, pairingID, hostID)
	if err != nil {
		return false, err
	}
	n, err := result.RowsAffected()
	return n != 0, err
}

func (s *Store) Claim(d pairing.Device, code string) (pairing.Pair, error) {
	var p pairing.Pair
	if d.Role != pairing.Mobile {
		return p, pairing.ErrForbidden
	}
	err := s.transaction(func(tx *sql.Tx) error {
		now := s.now()
		if _, err := tx.Exec(`DELETE FROM offers WHERE expires_at<=?`, now.Unix()); err != nil {
			return err
		}
		if _, err := tx.Exec(`DELETE FROM pairings WHERE expires_at IS NOT NULL AND expires_at<=?`, now.Unix()); err != nil {
			return err
		}
		var pairingID, host string
		err := tx.QueryRow(`SELECT pairing_id,host_id FROM offers WHERE code_hash=? AND expires_at>?`,
			pairing.Digest(code), now.Unix()).Scan(&pairingID, &host)
		if errors.Is(err, sql.ErrNoRows) {
			return pairing.ErrCode
		}
		if err != nil {
			return err
		}
		if _, err = tx.Exec(`DELETE FROM offers WHERE pairing_id=?`, pairingID); err != nil {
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
		_, err = tx.Exec(`INSERT INTO pairings(id,host_id,mobile_id,created_at,expires_at) VALUES(?,?,?,?,?)`,
			pairingID, host, d.ID, now.Unix(), now.Add(pairing.TTL).Unix())
		if err != nil {
			return err
		}
		p, err = getPair(tx, d.ID, pairingID, now.Unix())
		return err
	})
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
		if _, err = tx.Exec(`DELETE FROM offers WHERE host_id=?`, id); err != nil {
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
