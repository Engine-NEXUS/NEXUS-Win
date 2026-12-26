// Live check of change 283 in an isolated NEXUS (scripts/run-isolated-test.ps1): real programs named codex.exe (copies of
// cmd.exe) report a start through this copy's own hook script and curl, and are then closed.
// The test profile needs `agentMonitor: true` and `powerCommands: false` (checked first).
//
//   node scripts/test-closed-agent-e2e.mjs [plan]   (plan = only part 3)   env: PORT (9333), LOG
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { spawn } from 'node:child_process';

const { LOG } = process.env;
const PORT = Number(process.env.PORT || 9333);
const profile = path.join(process.env.APPDATA, 'com.nexus.assistant.contributor');
const settings = JSON.parse(fs.readFileSync(path.join(profile, 'settings.json'), 'utf8'));
if (settings.powerCommands !== false || settings.agentMonitor !== true) throw new Error('the test profile needs powerCommands false and agentMonitor true');
const hook = path.join(profile, 'agent_hooks', 'nexus-agent-event.cmd');
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const text = () => fs.readFileSync(LOG, 'utf8').replace(/\x1b\[[0-9;]*m/g, '');
let failed = 0;
const check = (name, ok, detail = '') => { console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`); if (!ok) failed++; };
async function until(re, from, ms) {
  const t0 = Date.now();
  while (Date.now() - t0 < ms) { const m = re.exec(text().slice(from)); if (m) return { m, s: ((Date.now() - t0) / 1000).toFixed(1) }; await sleep(100); }
  return null;
}
const stage = (await (await fetch(`http://127.0.0.1:${PORT}/json/list`)).json()).find((t) => t.url.includes('stage.html'));
const ws = new WebSocket(stage.webSocketDebuggerUrl);
await new Promise((r) => (ws.onopen = r));
let id = 0; const pending = new Map();
ws.onmessage = (m) => { const d = JSON.parse(m.data); pending.get(d.id)?.(d.result?.result?.value); pending.delete(d.id); };
const js = (expression) => new Promise((r) => { pending.set(++id, r); ws.send(JSON.stringify({ id, method: 'Runtime.evaluate', params: { expression, awaitPromise: true, returnByValue: true } })); });
const invoke = (cmd, args = {}) => js(`window.__TAURI_INTERNALS__.invoke(${JSON.stringify(cmd)}, ${JSON.stringify(args)}).then(v => JSON.stringify(v ?? null)).catch(e => "ERR " + e)`);

const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'nexus-closed-agent-'));
const exe = path.join(dir, 'codex.exe');
fs.copyFileSync(process.env.ComSpec, exe);
function openAgent(name) {
  fs.writeFileSync(path.join(dir, `${name}.json`), JSON.stringify({ session_id: name, cwd: 'C:\\work' }));
  const bat = path.join(dir, `${name}.bat`);
  fs.writeFileSync(bat, `@echo off\r\ncmd /d /c ""${hook}" codex start" < "%~dp0${name}.json"\r\nset /p x=\r\n`);
  return spawn(exe, ['/d', '/c', bat], { stdio: ['pipe', 'ignore', 'ignore'], windowsHide: true });
}
const open = [];
let from = 0;
try {
  if (process.argv[2] !== 'plan') {
  // 1. two windows, one is closed
  from = text().length;
  const a = openAgent('live-a'), b = openAgent('live-b');
  open.push(a, b);
  const bound = await until(/codex session runs in process (\d+)[\s\S]*codex session runs in process (\d+)/, from, 10_000);
  const pids = [a.pid, b.pid].sort().join();
  check('NEXUS found the two programs behind the messages', !!bound && [Number(bound.m[1]), Number(bound.m[2])].sort().join() === pids, pids);
  const held = await until(/agent monitor: screen hold taken/, from, 10_000);
  check('the pill came up and the screen is kept on', !!held && /agent island: Hidden -> /.test(text().slice(from)));
  await sleep(6000);
  check('open and quiet: both still tracked', !/session ended/.test(text().slice(from)));
  from = text().length;
  a.kill();
  const one = await until(/codex session ended \(its program is gone\); (\d+) running task\(s\) dropped, others running: (\w+)/, from, 10_000);
  check('the closed one is dropped, the other stays', one?.m[1] === '1' && one?.m[2] === 'true', one ? `${one.s} s` : 'never');
  await sleep(3000);
  check('the pill stays for the other one', !/-> Hidden|screen hold released/.test(text().slice(from)));

  // 2. the last one is closed
  from = text().length;
  b.kill();
  const last = await until(/codex session ended \(its program is gone\); (\d+) running task\(s\) dropped, others running: (\w+)/, from, 10_000);
  check('the last one is dropped too', last?.m[1] === '1' && last?.m[2] === 'false', last ? `${last.s} s` : 'never');
  const hidden = await until(/agent island: \w+ -> Hidden/, from, 10_000);
  check('the pill goes away', !!hidden, hidden ? `${hidden.s} s after that` : 'never');
  const released = await until(/agent monitor: screen hold released/, from, 20_000);
  check('the screen may turn off again', !!released);
  check('nothing was announced as finished', !/speaking '[^']*(finished|done)/i.test(text().slice(from)));

  }

  // 3. a plan that waits for an agent which is then closed
  const c = openAgent('live-c');
  open.push(c);
  await sleep(4000);
  from = text().length;
  await invoke('orchestrator_process', { transcript: "when codex is done, power off the pc", dialogContext: null, turnContext: null });
  const opening = await until(/tts: speaking '([^\n]*)'/, from, 15_000);
  check('it is taken as a plan that only tells (power is switched off in this test copy)', /only tell you when/.test(opening?.m[1] ?? ''), opening?.m[1] ?? 'silence');
  const following = await until(/\[WATCH-POWER\] following Codex/, from, 20_000);
  check('the plan follows the agent', !!following);
  await sleep(2000);
  from = text().length;
  c.kill();
  const said = await until(/\[WATCH-POWER\] say: ([^\n]*)/, from, 85_000);
  check('the plan says that the agent was closed', /closed before it finished/.test(said?.m[1] ?? ''), said ? `${said.s} s: ${said.m[1]}` : 'silence');
  const over = await until(/\[WATCH-POWER\] stopped watching/, from, 10_000);
  check('the plan is over', !!over);
} finally {
  for (const p of open) p.kill();
  ws.close();
  await sleep(500);
  fs.rmSync(dir, { recursive: true, force: true });
}
console.log(failed ? `${failed} check(s) failed` : 'all checks passed');
process.exit(failed ? 1 : 0);
