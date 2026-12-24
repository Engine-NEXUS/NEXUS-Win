// Live test of "open <app> and type <text>" (change 260) on the REAL desktop: it takes over the screen for a few minutes.
// Speech goes through the fake microphone (NEXUS_FAKE_MIC_DIR) of a contributor-profile debug build. A decoy window with a
// text box is in front when each phrase starts, so words typed into the wrong window are caught.
//
// It refuses to start while any Notepad is open, closes only programs it saw appear, and puts Notepad's saved tabs back.
// Reading Notepad's text while letters arrive makes Notepad lose some (measured 2026-12-21: read 7 of 10 right, left alone
// 5 of 5), so nothing is read before the app's log says the typing is over.
// Environment: PORT (9333), NEXUS_FAKE_MIC_DIR, SPEECH_DIR, APP_LOG (the test copy's log), OUT.
import fs from 'node:fs';
import path from 'node:path';
import { execFileSync, spawn } from 'node:child_process';

const PORT = Number(process.env.PORT || 9333), MIC = process.env.NEXUS_FAKE_MIC_DIR, SPEECH = process.env.SPEECH_DIR, LOG = process.env.APP_LOG;
if (!MIC || !SPEECH || !LOG || !fs.existsSync(LOG)) { console.error('set NEXUS_FAKE_MIC_DIR, SPEECH_DIR and APP_LOG'); process.exit(2); }
const OUT = process.env.OUT || path.join(SPEECH, 'open-and-type-report.json');
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const PROBE = path.join(import.meta.dirname, 'open-and-type-probe.ps1');
const ps = (...a) => execFileSync('powershell', ['-NoProfile', '-ExecutionPolicy', 'Bypass', ...a]).toString().trim();
const probe = (...a) => JSON.parse(ps('-File', PROBE, ...a));
const pids = (n) => ps('-Command', `Get-Process ${n} -EA SilentlyContinue | % Id; exit 0`).split(/\s+/).filter(Boolean).map(Number);
const D = 'Microsoft David Desktop', Z = 'Microsoft Zira Desktop';
// `types`: what must end up in Notepad, compared without case and punctuation. `null`: nothing may be typed anywhere.
const CASES = [
  { say: 'Open notepad and type hello.', voice: D, types: 'hello' },
  { say: 'Open notepad and then type good morning everyone.', voice: Z, types: 'good morning everyone' },
  { say: 'Nexus, open notepad and type this is a longer sentence for the test.', voice: D, types: 'this is a longer sentence for the test' },
  { say: 'Open notepad then type hello world.', voice: Z, types: 'hello world', keep: true },
  { say: 'Open notepad and type one more line.', voice: D, types: 'one more line', also: 'hello world' }, // Notepad already open: the old text stays
  { say: "Don't open notepad and type hello.", voice: Z, types: null, opens: 0 },
  { say: 'Open paint and type hello.', voice: D, types: null, app: 'mspaint', says: "can't find a text box" }, // its only box is Zoom
];
const typings = () => fs.readFileSync(LOG, 'utf8').match(/\[DICT\] (inserted_chars=.*|not typed.*)/g) || [];
const norm = (s) => (s || '').toLowerCase().replace(/[^a-z0-9]+/g, ' ').trim();

if (pids('LogonUI').length) { console.error('the screen is locked: unlock it first'); process.exit(2); }
if (pids('notepad').length || pids('mspaint').length) { console.error('Notepad or Paint is open: close it first, this test never touches your windows'); process.exit(2); }
const state = path.join(process.env.LOCALAPPDATA, 'Packages', 'Microsoft.WindowsNotepad_8wekyb3d8bbwe', 'LocalState');
const backup = path.join(SPEECH, 'notepad-state');
fs.rmSync(backup, { recursive: true, force: true });
for (const d of ['TabState', 'WindowState']) if (fs.existsSync(path.join(state, d))) fs.cpSync(path.join(state, d), path.join(backup, d), { recursive: true });
async function closeApps() {
  for (const n of ['notepad', 'mspaint']) for (const p of pids(n)) { try { process.kill(p); } catch { /* gone */ } }
  await sleep(1000);
  for (const d of ['TabState', 'WindowState']) {
    if (!fs.existsSync(path.join(backup, d))) continue;
    const kept = new Set(fs.readdirSync(path.join(backup, d)));
    for (const f of fs.readdirSync(path.join(state, d))) if (!kept.has(f)) fs.rmSync(path.join(state, d, f), { force: true });
    for (const f of kept) fs.copyFileSync(path.join(backup, d, f), path.join(state, d, f));
  }
}

function speech(c) {
  const raw = path.join(SPEECH, `t-${c.voice === D ? 'd' : 'z'}-${norm(c.say).replace(/ /g, '-')}.wav`), out = `${raw}.padded`;
  if (!fs.existsSync(raw)) ps('-File', path.join(import.meta.dirname, 'make-test-speech.ps1'), '-Text', c.say, '-Out', raw, '-Voice', c.voice, '-Rate', '0');
  const b = fs.readFileSync(raw), at = b.indexOf('data'), len = b.readUInt32LE(at + 4), quiet = Buffer.alloc(80000);
  const head = Buffer.from(b.subarray(0, at + 8));
  head.writeUInt32LE(len + quiet.length, at + 4); head.writeUInt32LE(at + len + quiet.length, 4);
  fs.writeFileSync(out, Buffer.concat([head, b.subarray(at + 8, at + 8 + len), quiet]));
  return { file: out, ms: len / 32 };
}

const page = (await (await fetch(`http://127.0.0.1:${PORT}/json/list`)).json()).find((x) => x.url.includes('stage.html'));
if (!page) { console.error('no stage page: is the test copy running?'); process.exit(2); }
const ws = new WebSocket(page.webSocketDebuggerUrl);
await new Promise((r, j) => { ws.onopen = r; ws.onerror = j; });
let id = 0; const waiting = new Map();
ws.onmessage = (m) => { const d = JSON.parse(m.data); waiting.get(d.id)?.(d); waiting.delete(d.id); };
const js = (expression) => new Promise((res) => { const i = ++id; waiting.set(i, res); ws.send(JSON.stringify({ id: i, method: 'Runtime.evaluate', params: { expression, awaitPromise: true, returnByValue: true } })); }).then((r) => r.result?.result?.value);
const inv = async (cmd, a = {}) => { const s = await js(`window.__TAURI_INTERNALS__.invoke(${JSON.stringify(cmd)}, ${JSON.stringify(a)}).then(v => JSON.stringify(v === undefined ? null : v)).catch(e => "ERR " + e)`); try { return JSON.parse(s); } catch { return s; } };
await js(`(() => { if (window.__typed) return 1; const c = window.__typed = { finals: [], results: [] };
  const on = (event, fn) => window.__TAURI_INTERNALS__.invoke('plugin:event|listen', { event, target: { kind: 'Any' }, handler: window.__TAURI_INTERNALS__.transformCallback(fn) });
  on('stt:transcript', (e) => c.finals.push({ at: Date.now(), text: e.payload.text || e.payload.raw_text || '' }));
  on('orchestrator:event', (e) => c.results.push({ at: Date.now(), p: e.payload }));
  return 1; })()`);
const before = await inv('get_settings');
if (!before || typeof before !== 'object') { console.error('the test copy does not answer:', before); process.exit(2); }
await inv('settings_patch', { patch: { sttLiveCaptions: false, localSttOnly: true, actWhileSpeaking: false } });
fs.mkdirSync(MIC, { recursive: true });

const decoyFile = path.join(SPEECH, 'decoy.txt');
const decoy = spawn('powershell', ['-NoProfile', '-STA', '-ExecutionPolicy', 'Bypass', '-File', PROBE, '-Decoy', decoyFile], { windowsHide: false, stdio: 'ignore' });
const report = [];
let stopped = null;
try {
  await sleep(4000);
  for (const [n, c] of CASES.entries()) {
    const s = speech(c);
    fs.writeFileSync(decoyFile, '');
    let front = probe('-Front', String(decoy.pid));
    if (front.pid !== decoy.pid) { await sleep(1500); front = probe('-Front', String(decoy.pid)); }
    if (front.pid !== decoy.pid) { stopped = `could not put the decoy window in front (${front.front} is)`; break; }
    const app = c.app || 'notepad', had = new Set(pids(app));
    await js('(() => { window.__typed.finals.length = 0; window.__typed.results.length = 0; return 1; })()');
    const typedBefore = typings().length;
    await inv('start_stt_capture', { origin: null, noSpeechMs: 8000 });
    await sleep(700);
    const wav = path.join(MIC, `t${n}-${Date.now()}.wav`);
    fs.copyFileSync(s.file, `${wav}.tmp`); fs.renameSync(`${wav}.tmp`, wav);
    const limit = Date.now() + s.ms + 40000;
    let cap;
    do { await sleep(150); cap = JSON.parse(await js('JSON.stringify(window.__typed)')); } while (!cap.finals.length && Date.now() < limit);
    const heardAt = cap.finals[0]?.at;
    const until = Date.now() + 15000;
    while (Date.now() < until && typings().length === typedBefore) await sleep(200);
    const typed = typings().slice(typedBefore);
    const tookMs = heardAt ? Date.now() - heardAt : null;
    await sleep(1500); // a second, late insertion would show up here
    const seen = probe();
    cap = JSON.parse(await js('JSON.stringify(window.__typed)'));
    const opened = pids(app).filter((p) => !had.has(p)).length, wrong = fs.readFileSync(decoyFile, 'utf8');
    const bad = [];
    if (!cap.finals.length) bad.push('no transcript');
    if (wrong) bad.push(`WRONG WINDOW got "${wrong}"`);
    if (c.types) {
      const want = norm(c.types), got = norm(seen.notepad);
      if (got.split(want).length !== 2) bad.push(`Notepad has "${seen.notepad}"`);
      if (c.also && !got.includes(norm(c.also))) bad.push('the text already there was lost');
    } else if (norm(seen.notepad)) bad.push(`typed "${seen.notepad}"`);
    const said = cap.results.map((x) => x.p.text || '').join(' ');
    if (c.says && !said.toLowerCase().includes(c.says)) bad.push(`said "${said.trim()}"`);
    if (c.types && !(typed.length === 1 && typed[0].includes('verified=true'))) bad.push(`NEXUS did not confirm the text (${typed.join(' | ') || 'typed nothing'})`);
    if (c.opens !== undefined && opened !== c.opens) bad.push(`opened ${opened}, expected ${c.opens}`);
    const r = { say: c.say, heard: cap.finals[0]?.text ?? null, notepad: seen.notepad, front: seen.front, opened, wrong, tookMs: c.types ? tookMs : null, pass: !bad.length, why: bad.join('; '), replies: cap.results.map((x) => JSON.stringify(x.p).slice(0, 260)) };
    report.push(r);
    console.log(`${r.pass ? 'PASS' : 'FAIL'}  ${c.say}${r.why ? '  -> ' + r.why : ''}\n      heard: ${r.heard} | Notepad: ${JSON.stringify(r.notepad)} | in front: ${r.front} | opened ${opened} | ${r.tookMs ?? '-'} ms after the transcript`);
    for (const x of r.replies) console.log(`      ${x}`);
    await inv('stop_tts');
    if (!c.keep) await closeApps();
    await sleep(8500); // the opener refuses a repeat launch within 8 s
  }
} finally {
  await closeApps();
  decoy.kill();
  await inv('settings_patch', { patch: { sttLiveCaptions: before.sttLiveCaptions, localSttOnly: before.localSttOnly, actWhileSpeaking: before.actWhileSpeaking ?? false } });
  ws.close();
  fs.writeFileSync(OUT, JSON.stringify(report, null, 2));
}
if (stopped) console.error(`stopped: ${stopped}`);
console.log(`\n${report.filter((r) => r.pass).length} of ${CASES.length} passed; report ${OUT}`);
process.exit(!stopped && report.length === CASES.length && report.every((r) => r.pass) ? 0 : 1);
