// Live check of change 282 in an isolated NEXUS (scripts/run-isolated-test.ps1), with spoken words played through the real
// microphone path (NEXUS_FAKE_MIC_DIR, debug build). Two runs:
//   answer      start the copy with NEXUS_BOOT_REHEARSAL=1. The start-up question is asked, the answer is spoken 4 s after it
//               ended (the window used to close after 1.5 s), then "shut down the laptop" is spoken as a normal command.
//   no-engine   start a copy whose speech server cannot run. A spoken command must be answered with the reason, quickly.
// The profile has `powerCommands: false`: the copy would really shut this computer down otherwise. It is checked first.
//
//   node scripts/test-answer-and-no-engine-e2e.mjs answer|no-engine <folder with no.wav, shutdown.wav>
//   env: PORT (9333), LOG, NEXUS_FAKE_MIC_DIR
import fs from 'node:fs';
import path from 'node:path';

const [mode, speech] = process.argv.slice(2);
const { LOG, NEXUS_FAKE_MIC_DIR: DIR } = process.env;
const PORT = Number(process.env.PORT || 9333);
const settings = path.join(process.env.APPDATA, 'com.nexus.assistant.contributor', 'settings.json');
if (JSON.parse(fs.readFileSync(settings, 'utf8')).powerCommands !== false) throw new Error('powerCommands must be false in the test profile');
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const text = () => fs.readFileSync(LOG, 'utf8').replace(/\x1b\[[0-9;]*m/g, '');
let failed = 0;
const check = (name, ok, detail = '') => { console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`); if (!ok) failed++; };
async function until(re, from, ms) {
  const t0 = Date.now();
  while (Date.now() - t0 < ms) { const m = re.exec(text().slice(from)); if (m) return { m, ms: Date.now() - t0 }; await sleep(100); }
  return null;
}
const say = (name) => { const tmp = path.join(DIR, `${name}.tmp`); fs.copyFileSync(path.join(speech, `${name}.wav`), tmp); fs.renameSync(tmp, path.join(DIR, `${Date.now()}-${name}.wav`)); };
const stage = (await (await fetch(`http://127.0.0.1:${PORT}/json/list`)).json()).find((t) => t.url.includes('stage.html'));
const ws = new WebSocket(stage.webSocketDebuggerUrl);
await new Promise((r) => (ws.onopen = r));
let id = 0; const pending = new Map();
ws.onmessage = (m) => { const d = JSON.parse(m.data); pending.get(d.id)?.(d.result?.result?.value); pending.delete(d.id); };
const js = (expression) => new Promise((r) => { pending.set(++id, r); ws.send(JSON.stringify({ id, method: 'Runtime.evaluate', params: { expression, awaitPromise: true, returnByValue: true } })); });
const invoke = (cmd, args = {}) => js(`window.__TAURI_INTERNALS__.invoke(${JSON.stringify(cmd)}, ${JSON.stringify(args)}).then(v => JSON.stringify(v ?? null)).catch(e => "ERR " + e)`);
const orb = () => js(`(document.querySelector('[class*="avatar-wrap--"]')?.className ?? 'none')`);

async function command(name) {
  const from = text().length;
  await invoke('start_stt_capture', { origin: null, noSpeechMs: 8000 });
  await sleep(400);
  say(name);
  return from;
}

if (mode === 'answer') {
  const mic = await until(/\[BOOT\] the microphone can hear \(waited (\d+) ms\)/, 0, 60_000);
  check('the question waited for the microphone', !!mic, mic ? `${mic.m[1]} ms` : 'no line');
  const q = await until(/stt-capture: opened early by Rust at the end of the question/, 0, 60_000);
  check('the answer window opened', !!q);
  const from = text().indexOf('opened early by Rust');
  const engine = /lazy_stt: starting STT server/.exec(text())?.index ?? Infinity;
  check('the speech engine started loading before the question', engine < from);
  await sleep(1000);
  console.log('      orb while listening:', await orb());
  await sleep(3000);
  check('the window is still open 4 s after the question', !/not claimed by the screen/.test(text()) && /follow-up claimed/.test(text().slice(from)));
  say('no');
  const heard = await until(/stt-capture: transcript = '([^']*)'/, from, 40_000);
  check('the answer was heard', /^no/i.test(heard?.m[1] ?? ''), heard?.m[1] ?? 'nothing');
  const reply = await until(/tts: speaking '([^']*)'/, from, 15_000);
  check('NEXUS answered it', !!reply, reply?.m[1] ?? 'silence');
  await sleep(5000);
  const f2 = await command('shutdown');
  const t = await until(/stt-capture: transcript = '([^']*)', intent = (\S+)/, f2, 40_000);
  check('"shut down the laptop" was heard and understood', /power/.test(t?.m[2] ?? ''), t ? `${t.m[1]} -> ${t.m[2]}, ${t.ms} ms` : 'nothing');
  const r2 = await until(/tts: speaking '([^']*)'/, f2, 15_000);
  check('it reached the power command (switched off in this test copy)', /switched off/i.test(r2?.m[1] ?? ''), r2?.m[1] ?? 'silence');
} else {
  const from = await command('shutdown');
  const end = await until(/stt-capture: \d+ samples .*starting transcription/, from, 15_000);
  const t0 = Date.now();
  const r = await until(/tts: speaking '([^\n]*)'/, from, 60_000);
  check('NEXUS says why it cannot hear', /speech/i.test(r?.m[1] ?? ''), r?.m[1] ?? 'silence');
  check('within 10 s of the last word', !!end && !!r && Date.now() - t0 < 10_000, `${((Date.now() - t0) / 1000).toFixed(1)} s, it was 101 s`);
  let state = '';
  for (let i = 0; i < 80 && !/--idle|none/.test(state); i++) { await sleep(500); state = await orb(); }
  check('the orb goes back to idle after the line', /--idle|none/.test(state), state);
}
ws.close();
process.exit(failed ? 1 : 0);
