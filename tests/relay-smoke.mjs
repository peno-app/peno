// Run from the repository root: node --test tests/relay-smoke.mjs (Node 22.13+).
// Only synthetic inputs. This verifies the relay, not endpoint authentication or E2EE.
import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { randomBytes } from 'node:crypto';
import { once } from 'node:events';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { createInterface } from 'node:readline';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';

const relay = fileURLToPath(new URL('../relay/', import.meta.url));
const random = () => randomBytes(32).toString('base64url');
const code = () => randomBytes(24).toString('base64url');

async function connect(url, hello) {
  const socket = new WebSocket(url);
  const frames = [];
  const waiting = [];
  socket.onmessage = event => {
    const frame = JSON.parse(event.data);
    if (waiting.length) waiting.shift()(frame);
    else frames.push(frame);
  };
  const send = (type, fields = {}) => socket.send(JSON.stringify({ v: 2, type, ...fields }));
  const read = async type => {
    const frame = frames.shift() ?? await new Promise(resolve => waiting.push(resolve));
    assert.equal(frame.v, 2);
    assert.equal(frame.type, type);
    return frame;
  };
  await once(socket, 'open');
  send('hello', hello);
  return { send, read, socket };
}

test('relayd binary: pair, splice, restart, restore and revoke', { timeout: 90000 }, async t => {
  const cwd = mkdtempSync(join(tmpdir(), 'relay-'));
  const bin = join(cwd, 'relayd');
  const config = ['-config', 'config.json'];
  const admin = (...args) => execFileSync(bin, [...config, ...args], { cwd, encoding: 'utf8' });
  let process;
  async function stop() {
    if (process?.exitCode === null && process.signalCode === null) {
      const done = once(process, 'exit');
      process.kill('SIGTERM');
      assert.deepEqual(await done, [0, null]);
    }
  }
  async function start() {
    process = spawn(bin, config, { cwd, stdio: ['ignore', 'ignore', 'pipe'] });
    const lines = createInterface({ input: process.stderr });
    const [line] = await Promise.race([once(lines, 'line'), once(process, 'exit')]);
    const [, address] = /listening on (127\.0\.0\.1:\d+)/.exec(line) ?? [];
    assert.ok(address, `startup failed: ${line}`);
    const response = await fetch(`http://${address}/healthz`);
    assert.equal(response.status, 200);
    assert.equal(await response.text(), 'ok\n');
    return `ws://${address}/v2/ws`;
  }
  t.after(async () => {
    try { await stop(); } finally { rmSync(cwd, { recursive: true, force: true }); }
  });
  execFileSync('go', ['build', '-o', bin, './cmd/relayd'], { cwd: relay });
  writeFileSync(join(cwd, 'config.json'), JSON.stringify({ listen: '127.0.0.1:0' }));
  let url = await start();
  let host = await connect(url, { role: 'host', device_id: `host_${random()}`, public_key: random() });
  let mobile = await connect(url, { role: 'mobile', device_id: `mobile_${random()}`, public_key: random() });
  const credentials = async peer => {
    const { device_id, token } = await peer.read('welcome');
    return { device_id, token };
  };
  const h = await credentials(host), m = await credentials(mobile);
  assert.equal(admin('devices').trim().split('\n').length, 2);
  const pairing_id = `pair_${random()}`;
  const invite_code = code();
  const expires_at = Math.floor(Date.now() / 1000) + 300;
  host.send('offer_register', { pairing_id, code: invite_code, expires_at });
  assert.deepEqual(await host.read('offer_registered'), { v: 2, type: 'offer_registered', pairing_id, expires_at });
  mobile.send('pair_claim', { code: invite_code });
  const pending = await mobile.read('pair_status');
  assert.equal(pending.pairing_id, pairing_id);
  assert.equal(pending.state, 'pending');
  assert.equal((await host.read('pair_status')).pairing_id, pairing_id);
  for (const peer of [host, mobile]) {
    peer.send('pair_confirm', { pairing_id });
    await host.read('pair_status');
    await mobile.read('pair_status');
  }
  async function exchange() {
    host.send('splice', { pairing_id });
    assert.equal((await host.read('splice_status')).online, false);
    mobile.send('splice', { pairing_id });
    assert.equal((await host.read('splice_status')).online, true);
    assert.equal((await mobile.read('splice_status')).online, true);
    const payload = random();
    mobile.send('data', { pairing_id, payload });
    assert.equal((await host.read('data')).payload, payload);
  }
  await exchange();
  await stop();
  url = await start();
  host = await connect(url, h);
  mobile = await connect(url, m);
  for (const peer of [host, mobile]) assert.equal((await peer.read('welcome')).token, undefined);
  await exchange();
  assert.equal(JSON.parse(admin('metrics')).connected, 2);
  assert.equal(admin('revoke', m.device_id), 'revoked\n');
  assert.equal((await host.read('unpaired')).pairing_id, pairing_id);
  const revoked = await connect(url, m);
  assert.equal((await revoked.read('error')).error, 'unauthorized');
  host.socket.close();
});
