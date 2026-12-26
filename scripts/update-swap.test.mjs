import { test } from 'node:test';
import assert from 'node:assert/strict';
import { mkdtempSync, writeFileSync, existsSync, readdirSync, mkdirSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { parseHookScript, taskProgram, leftovers, newestLeftover, moveAside, swapRunning, dataDir, freeLinkerOutput } from './update-swap.mjs';

const SCRIPT = 'curl.exe -s -X POST "http://127.0.0.1:39220/agent-event?agent=%AG%" -H "Authorization: Bearer abcdefABCDEF0123456789_-xyz" -H "x"';

test('the token and port are read from the hook script, and junk gives nothing', () => {
  assert.deepEqual(parseHookScript(SCRIPT), { token: 'abcdefABCDEF0123456789_-xyz', port: 39220 });
  assert.equal(parseHookScript('no token here'), null);
  assert.equal(parseHookScript('Bearer short'), null);
});

test('the login task program is read from schtasks output', () => {
  assert.equal(taskProgram('Status: Ready\r\nTask To Run:   A:\\x\\nexus.exe --background\r\n'), 'A:\\x\\nexus.exe');
  assert.equal(taskProgram('Task To Run: "C:\\Program Files\\N\\nexus.exe" --background'), 'C:\\Program Files\\N\\nexus.exe');
  assert.equal(taskProgram('nothing'), null);
});

test('only moved-aside copies of this program are leftovers', () => {
  assert.deepEqual(leftovers('/r/nexus.exe', ['nexus.exe', 'nexus.exe.old-1', 'nexus-build.json', 'other.exe.old-2']), ['nexus.exe.old-1']);
});

test('moving aside renames the program, leaves a copy in its place, clears old leftovers, and does nothing without a program', () => {
  const dir = mkdtempSync(join(tmpdir(), 'swap-'));
  const exe = join(dir, 'nexus.exe');
  assert.equal(moveAside(exe), null, 'nothing to move');
  writeFileSync(exe, 'old program');
  writeFileSync(join(dir, 'nexus.exe.old-1'), 'older');
  const aside = moveAside(exe, () => {}, 42);
  assert.equal(aside, `${exe}.old-42`);
  assert.ok(existsSync(aside));
  assert.equal(readFileSync(exe, 'utf8'), 'old program', 'a build cut off after this point still leaves the login task a program');
  assert.deepEqual(readdirSync(dir).sort(), ['nexus.exe', 'nexus.exe.old-42']);
});

test('a program lost to an interrupted build is restored from the newest leftover, never deleted with it (2026-12-14)', () => {
  const dir = mkdtempSync(join(tmpdir(), 'swap-'));
  const exe = join(dir, 'nexus.exe');
  writeFileSync(join(dir, 'nexus.exe.old-5'), 'older');
  writeFileSync(join(dir, 'nexus.exe.old-90'), 'newest');
  const aside = moveAside(exe, () => {}, 100);
  assert.equal(aside, `${exe}.old-100`);
  assert.equal(readFileSync(exe, 'utf8'), 'newest');
  assert.equal(readFileSync(aside, 'utf8'), 'newest');
  assert.deepEqual(readdirSync(dir).sort(), ['nexus.exe', 'nexus.exe.old-100']);
  assert.equal(newestLeftover(exe, ['nexus.exe.old-7', 'nexus.exe.old-12', 'x']), 'nexus.exe.old-12');
  assert.equal(newestLeftover(exe, ['nexus.exe']), null);
});

function setup(profile = 'personal') {
  const appdata = mkdtempSync(join(tmpdir(), 'swap-appdata-'));
  const env = { APPDATA: appdata };
  const hooks = join(dataDir(env, profile), 'agent_hooks');
  mkdirSync(hooks, { recursive: true });
  writeFileSync(join(hooks, 'nexus-agent-event.cmd'), SCRIPT);
  return env;
}

test('a running copy is asked to quit with its token, and the login task starts the new program', async () => {
  const env = setup();
  const exe = 'A:\\x\\nexus.exe';
  const sent = [];
  let health = 0;
  const fetchImpl = async (url, opts = {}) => {
    sent.push({ url, auth: opts.headers?.Authorization });
    if (url.endsWith('/app/quit-for-update')) return { status: 202 };
    if (++health >= 2) throw new Error('closed');
    return { status: 200 };
  };
  const ran = [];
  const run = (cmd, args) => {
    ran.push(args.join(' '));
    return args[0] === '/query' ? { status: 0, stdout: `Task To Run: ${exe} --background` } : { status: 0 };
  };
  const r = await swapRunning({ exe, env, profile: 'personal', fetchImpl, run, sleep: async () => {} });
  assert.deepEqual(r, { asked: true, accepted: true, closed: true, started: true });
  assert.equal(sent[0].url, 'http://127.0.0.1:39220/app/quit-for-update');
  assert.equal(sent[0].auth, 'Bearer abcdefABCDEF0123456789_-xyz');
  assert.ok(ran.includes('/run /tn NEXUS'));
});

test('nothing is started when the task runs another program, NEXUS is not running, or it refuses', async () => {
  const env = setup();
  const quitThenClosed = async url => { if (url.endsWith('/app/quit-for-update')) return { status: 202 }; throw new Error('closed'); };
  const other = (cmd, args) => (args[0] === '/query' ? { status: 0, stdout: 'Task To Run: C:\\elsewhere\\nexus.exe' } : assert.fail('must not run the task'));
  assert.equal((await swapRunning({ exe: 'A:\\x\\nexus.exe', env, profile: 'personal', fetchImpl: quitThenClosed, run: other, sleep: async () => {} })).started, false);
  const down = async () => { throw new Error('refused'); };
  assert.deepEqual(await swapRunning({ exe: 'A:\\x\\nexus.exe', env, profile: 'personal', fetchImpl: down, run: () => assert.fail(), sleep: async () => {} }), { asked: false, reason: 'not running' });
  const old = async () => ({ status: 404 });
  assert.deepEqual(await swapRunning({ exe: 'A:\\x\\nexus.exe', env, profile: 'personal', fetchImpl: old, run: () => assert.fail(), sleep: async () => {} }), { asked: true, accepted: false });
  assert.equal((await swapRunning({ exe: 'x', env: {}, profile: 'personal' })).asked, false, 'no data folder: no request');
});

test('a copy that never closes keeps running and nothing is started', async () => {
  const env = setup();
  const busy = async url => (url.endsWith('/app/quit-for-update') ? { status: 202 } : { status: 200 });
  const r = await swapRunning({ exe: 'A:\\x\\nexus.exe', env, profile: 'personal', fetchImpl: busy, run: () => assert.fail(), sleep: async () => {}, waitMs: 2000 });
  assert.deepEqual(r, { asked: true, accepted: true, closed: false });
});

test('the file in deps/ that a running NEXUS holds is moved out of the linker\'s way, and only then', () => {
  const dir = mkdtempSync(join(tmpdir(), 'nexus-deps-'));
  try {
    mkdirSync(join(dir, 'deps'));
    const exe = join(dir, 'nexus.exe');
    const inner = join(dir, 'deps', 'nexus.exe');
    assert.equal(freeLinkerOutput(exe), null, 'a first build has nothing there');
    writeFileSync(inner, 'running');
    assert.equal(freeLinkerOutput(exe, () => {}, 5), null, 'a free file stays');
    assert.equal(freeLinkerOutput(exe, () => {}, 5, () => false), `${inner}.old-5`);
    assert.equal(existsSync(inner), false);
    assert.equal(readFileSync(`${inner}.old-5`, 'utf8'), 'running');
    writeFileSync(inner, 'new');
    freeLinkerOutput(exe);
    assert.deepEqual(readdirSync(join(dir, 'deps')), ['nexus.exe'], 'the next build clears it away');
  } finally { rmSync(dir, { recursive: true, force: true }); }
});
