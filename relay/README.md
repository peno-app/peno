# relay

Single-instance Go relay for the [Link v2 control protocol](../protocol/frames.md). A host daemon
and mobile client each open an outbound WSS connection. The relay authenticates each socket,
coordinates pairing and forwards opaque envelopes. It does **not** implement endpoint key
verification, encryption, agent execution, message storage or replay. Use synthetic payloads
for diagnostics or the endpoints' confirmed, encrypted foreground session link for chats.
TLS alone is not E2EE.

## Local integration

Run in `relay/` with Go 1.27 (the module selects Go 1.27.5):

```sh
go run ./cmd/relayd
```

Defaults: `ws://127.0.0.1:8080/v2/ws` (local development only), `GET /healthz`, `relay.db`,
`.relay-admin/admin.sock`, push disabled. Paths are relative to the working directory.
From another terminal in the same directory:

```sh
curl -fsS http://127.0.0.1:8080/healthz
go run ./cmd/relayd metrics
go run ./cmd/relayd devices
go run ./cmd/relayd revoke DEVICE_ID
go run ./cmd/relayd -version
```

For a configured server, use the same `-config FILE` **before** the admin command. Admin
operations use a private Unix socket (0600 in a 0700 directory), not a public HTTP route.
`revoke` immediately disconnects a device and invalidates all its pairings and its token;
`unpair` on the wire affects a single pairing. Metrics report current authenticated connections,
dropped deltas and reliable queue overflows since startup. No frame content is logged.

## Verify

```sh
go test -race ./...
go vet ./...
CGO_ENABLED=0 go build -trimpath -o relayd ./cmd/relayd
cd ..
node --test tests/relay-smoke.mjs
```

The Node test (22.13+) builds an isolated binary, uses two simulated clients, restarts the
process with the same SQLite database and verifies admin revocation. The Go tests include
WSS, [golden frames](../protocol/fixtures/relay-v2.jsonl), backpressure, timeouts, code expiry
and APNs using a stub transport. No Apple account or agent CLI is needed.

## Container image

Release images are published to `ghcr.io/peno-app/peno-relay` for `linux/amd64` and
`linux/arm64`. A stable `relay-vX.Y.Z` tag publishes `X.Y.Z` and updates `latest`; a prerelease
tag such as `relay-vX.Y.Z-beta.1` publishes only the exact version. Every build also publishes
a `sha-<12>` tag. `relayd -version` prints the version baked into the image.

For a Docker-only rebuild without pushing an app release tag, dispatch the workflow with an
explicit version:

```sh
gh workflow run relay-image.yml --ref main -f version=0.1.0
# Add -f publish_latest=true to also update :latest.
```

Run `gh run list --workflow relay-image.yml` to find the resulting run and image.

## Self-host

Use one instance per database. Restrict access to the state directory, config, backups and
secrets to the service account. Registration is open, not invite-only. Before public exposure,
set resource and traffic limits for the deployment and monitor database growth.

- **Published image + Compose + Caddy**: point a DNS name at the host and allow TCP 80/443.
  From `relay/`, run `export RELAY_DOMAIN=relay.example.com`, `docker compose pull relay`,
  `docker compose up -d`, and check `curl -fsS https://$RELAY_DOMAIN/healthz`. Clients dial
  `wss://$RELAY_DOMAIN/v2/ws`. Set `RELAY_IMAGE=ghcr.io/peno-app/peno-relay:X.Y.Z` to pin a
  version instead of `latest`. Use `docker compose up -d --build` to build from local source.
  `docker compose exec relay /relayd -config /etc/relay.json metrics` uses the private socket.
  Only Caddy publishes ports; the relay trusts Caddy's fixed IP. If changing the private
  subnet, update both `compose.yaml` and `deploy/container.json`. Preserve the named volumes.
- **Binary + systemd**: install the binary at `/usr/local/bin/relayd`, adapt
  [`deploy/relayd.example.json`](deploy/relayd.example.json) as `/etc/relayd.json`, install
  [`deploy/relayd.service`](deploy/relayd.service) under `/etc/systemd/system/`, then run
  `systemctl daemon-reload` and `systemctl enable --now relayd`. Terminate TLS on the same
  host, using [`deploy/Caddyfile`](deploy/Caddyfile) with upstream `127.0.0.1:8080` instead
  of `relay:8080`. The trusted proxy must overwrite `X-Real-IP` and `X-Forwarded-Proto`.
  Use a narrow trusted CIDR and firewall the private upstream. All other requests are denied.
- **Direct TLS**: omit `trusted_proxy`, set `tls_cert` and `tls_key` to readable PEM paths,
  set `listen` (e.g. `:8443`) and `public_url` to the external WSS endpoint. Restart after
  replacing certificates. The public URL is operator metadata, not a redirect or a default
  hardcoded into clients. Plain HTTP without a trusted proxy is restricted to loopback.

Configuration is strict JSON. The example shows default limits. The per-IP minute budget
counts upgrades and control requests (not data). Each device has one live socket. Slow peers
never silently lose spliced `data` ciphertext: `droppable` is ignored on the data path and queue
overflow closes the slow peer for reconnect and resync.
There is no offline delivery guarantee: clients must re-splice and resync on reconnect.

Optional `apns` config: `team_id`, `key_id`, `topic` (bundle id), `key_file` (absolute path to
an Apple PKCS#8 `.p8` key outside the repository), `sandbox` (boolean). Use credentials for
your own app. The official app's push credentials are not distributed. Only silent wakes are
sent, suppressed on active splices and limited to one attempt per phone per 30 seconds.
APNs device tokens are stored in SQLite; bearer tokens and pairing secrets are hashed.

For an online backup, use SQLite's `.backup` command on `relay.db`, or stop the service cleanly
and copy the database. Protect the backup like the original. Stop the service before restoring;
restoring an older backup can undo revocations, so reapply them before reopening access.
Restore the file as mode 0600, owned by the service account (`/data/state/relay.db` in the
Compose volume). Schema initialization is transactional (`user_version`); unsupported versions
fail startup.
