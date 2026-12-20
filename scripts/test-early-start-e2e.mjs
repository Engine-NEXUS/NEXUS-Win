// Live test of "act while the owner is still speaking" (feature 250 P5, early_turn.rs) in a real NEXUS: debug build,
// contributor profile, hidden desktop, speech played through the real microphone path (NEXUS_FAKE_MIC_DIR).
//
// For each phrase it reports: did the first clause start early, how long before or after the last spoken word, did the
// program really start, and how many times. A phrase marked `early: false` must never start anything early; one marked
// `opens: 0` must not start the program at all.
//
// Only classic programs are used (they open on the hidden desktop). A packaged app such as Notepad would open on the
// owner's real screen. Only processes that this script saw appear are closed.
//
//   node scripts/test-early-start-e2e.mjs [--set yes|no|all] [--only text] [--repeat N]
// Environment: PORT (9333), NEXUS_FAKE_MIC_DIR, SPEECH_DIR, OUT (a JSON report).
import fs from 'node:fs';
import path from 'node:path';
import { execFileSync } from 'node:child_process';

const PORT = Number(process.env.PORT || 9333);
const MIC = process.env.NEXUS_FAKE_MIC_DIR;
const SPEECH = process.env.SPEECH_DIR;
if (!MIC || !SPEECH) { console.error('set NEXUS_FAKE_MIC_DIR and SPEECH_DIR'); process.exit(2); }
const OUT = process.env.OUT || path.join(SPEECH, 'early-start-report.json');
const TIMING = path.join(process.env.APPDATA, 'com.nexus.assistant.contributor', 'ghost-timing.jsonl');
const arg = (n, d) => { const i = process.argv.indexOf(n); return i > 0 ? process.argv[i + 1] : d; };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const D = 'Microsoft David Desktop', Z = 'Microsoft Zira Desktop';

const YES = [
  { say: 'Open character map and type hello.', exe: 'charmap', voice: D },
  { say: 'Open character map and then type hello world.', exe: 'charmap', voice: Z },
  { say: 'Open character map and type good morning everyone, how are you today.', exe: 'charmap', voice: D },
  { say: 'Please open character map then type my name is Lucky.', exe: 'charmap', voice: Z },
  { say: 'Open remote desktop connection and type hello there my friend.', exe: 'mstsc', voice: D },
  { say: 'Open remote desktop connection and then type the number forty two.', exe: 'mstsc', voice: Z },
  { say: 'Nexus, open character map and type this is a longer sentence for the test.', exe: 'charmap', voice: D, rate: 2 },
  { say: 'Open character map and press enter.', exe: 'charmap', voice: Z, rate: 2 },
  { say: 'Open character map and write a short note about the meeting tomorrow.', exe: 'charmap', voice: Z },
  { say: 'Nexus open character map and then type testing one two three.', exe: 'charmap', voice: D },
].map((c) => ({ ...c, early: true, opens: 1 }));
const NO = [
  { say: "Don't open character map and type hello.", voice: D, opens: 0 },
  { say: 'Do not open character map, then type hello.', voice: Z, opens: 0 },
  { say: 'Never open character map and type hello.', voice: D, opens: 0 },
  { say: 'What happens if I open character map and type hello?', voice: Z, opens: 0 },
  { say: 'He said open character map and then he left the room.', voice: D, opens: 0 },
  { say: 'Yesterday I had to open character map and type everything again.', voice: Z, opens: 0 },
  { say: 'How do I open character map and type a symbol?', voice: D, opens: 0 },
  // a hedge inside the request: nothing may start before the whole sentence is known (what the full sentence then does is
  // the parser's business, so `opens` is only reported)
  { say: 'Open character map or maybe open remote desktop connection.', voice: Z },
  // one clause only: nothing to be early about, and it must open exactly once
  { say: 'Open character map.', voice: D, opens: 1 },
].map((c) => ({ exe: 'charmap', ...c, early: false }));

const set = arg('--set', 'all'), only = arg('--only', ''), repeat = Number(arg('--repeat', '1'));
let cases = [...(set !== 'no' ? YES : []), ...(set !== 'yes' ? NO : [])].filter((c) => c.say.toLowerCase().includes(only.toLowerCase()));
cases = Array.from({ length: repeat }, () => cases).flat();

/** The speech file for a phrase plus 2.5 s of silence (so the end of speech is found in silence, not in room noise), and the time its last sound ends. */
function speech(c) {
  const name = `${c.voice.includes('David') ? 'd' : 'z'}${c.rate || 0}-${c.say.toLowerCase().replace(/[^a-z0-9]+/g, '-').slice(0, 60)}`;
  const raw = path.join(SPEECH, `${name}.wav`), out = path.join(SPEECH, `${name}.padded`);
  if (!fs.existsSync(raw)) {
    execFileSync('powershell', ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', path.join(import.meta.dirname, 'make-test-speech.ps1'), '-Text', c.say, '-Out', raw, '-Voice', c.voice, '-Rate', String(c.rate || 0)]);
  }
  const b = fs.readFileSync(raw);
  const at = b.indexOf('data');
  const pcm = b.subarray(at + 8, at + 8 + b.readUInt32LE(at + 4));
  let last = 0;
  for (let i = 0; i + 1 < pcm.length; i += 2) if (Math.abs(pcm.readInt16LE(i)) > 500) last = i / 2;
  const quiet = Buffer.alloc(16000 * 2 * 2.5);
  for (let i = 0; i + 1 < quiet.length; i += 2) quiet.writeInt16LE(Math.round((Math.random() - 0.5) * 8), i);
  const head = Buffer.from(b.subarray(0, at + 8));
  head.writeUInt32LE(pcm.length + quiet.length, at + 4);
  head.writeUInt32LE(head.length - 8 + pcm.length + quiet.length, 4);
  fs.writeFileSync(out, Buffer.concat([head, pcm, quiet]));
  return { file: out, endMs: last / 16 };
}

const procs = (exe) => {
  const s = execFileSync('powershell', ['-NoProfile', '-Command', `Get-Process ${exe} -EA SilentlyContinue | ForEach-Object { "$($_.Id) $(([DateTimeOffset]$_.StartTime).ToUnixTimeMilliseconds())" }; exit 0`]).toString();
  return s.split(/\r?\n/).filter(Boolean).map((l) => { const [pid, at] = l.trim().split(' ').map(Number); return { pid, at }; });
};
const timing = () => (fs.existsSync(TIMING) ? fs.readFileSync(TIMING, 'utf8').split('\n').filter(Boolean).map((l) => JSON.parse(l)) : []);

const page = (await (await fetch(`http://127.0.0.1:${PORT}/json/list`)).json()).find((x) => x.url.includes('stage.html'));
if (!page) { console.error('no stage page: is the test copy running?'); process.exit(2); }
const ws = new WebSocket(page.webSocketDebuggerUrl);
await new Promise((r, j) => { ws.onopen = r; ws.onerror = j; });
let id = 0; const waiting = new Map();
ws.onmessage = (m) => { const d = JSON.parse(m.data); waiting.get(d.id)?.(d); waiting.delete(d.id); };
const js = (expression) => new Promise((res) => { const i = ++id; waiting.set(i, res); ws.send(JSON.stringify({ id: i, method: 'Runtime.evaluate', params: { expression, awaitPromise: true, returnByValue: true } })); }).then((r) => r.result?.result?.value);
const inv = async (cmd, a = {}) => { const s = await js(`window.__TAURI_INTERNALS__.invoke(${JSON.stringify(cmd)}, ${JSON.stringify(a)}).then(v => JSON.stringify(v === undefined ? null : v)).catch(e => "ERR " + e)`); try { return JSON.parse(s); } catch { return s; } };
await js(`(() => { if (window.__early) return 1; const c = window.__early = { partials: [], finals: [], results: [] };
  const on = (event, fn) => window.__TAURI_INTERNALS__.invoke('plugin:event|listen', { event, target: { kind: 'Any' }, handler: window.__TAURI_INTERNALS__.transformCallback(fn) });
  on('stt:partial', (e) => c.partials.push({ at: Date.now(), text: e.payload.text }));
  on('stt:transcript', (e) => c.finals.push({ at: Date.now(), text: e.payload.text || e.payload.raw_text || '' }));
  on('orchestrator:event', (e) => c.results.push({ at: Date.now(), p: e.payload }));
  return 1; })()`);
const before = await inv('get_settings');
if (!before || typeof before !== 'object') { console.error('the test copy does not answer:', before); process.exit(2); }
// local speech engine only: no cloud requests for the recordings
await inv('settings_patch', { patch: { sttLiveCaptions: true, localSttOnly: true, actWhileSpeaking: true } });
const now = await inv('get_settings');
if (!now.sttLiveCaptions || !now.actWhileSpeaking || !now.localSttOnly) { console.error('settings were not accepted'); process.exit(2); }
fs.mkdirSync(MIC, { recursive: true });

const report = [];
for (const [n, c] of cases.entries()) {
  const s = speech(c);
  const old = new Set(procs(c.exe).map((p) => p.pid));
  const t0 = timing().length;
  await js('(() => { for (const k of ["partials","finals","results"]) window.__early[k].length = 0; return 1; })()');
  const started = await inv('start_stt_capture', { origin: null, noSpeechMs: 8000 });
  if (String(started).startsWith('ERR')) console.log('   capture:', started);
  await sleep(700);
  const wav = path.join(MIC, `${String(n).padStart(3, '0')}-${Date.now()}.wav`);
  fs.copyFileSync(s.file, `${wav}.tmp`); fs.renameSync(`${wav}.tmp`, wav);
  while (fs.existsSync(wav)) await sleep(5);
  const spokenEnd = Date.now() + s.endMs; // the file is queued right before it is renamed
  let cap; const limit = Date.now() + s.endMs + 25000;
  do { await sleep(100); cap = JSON.parse(await js('JSON.stringify(window.__early)')); } while (!cap.finals.length && Date.now() < limit);
  await sleep(6000);
  cap = JSON.parse(await js('JSON.stringify(window.__early)'));
  const lines = timing().slice(t0);
  const start = lines.filter((l) => l.type === 'early_start'), fin = lines.find((l) => l.type === 'early_final');
  const opened = procs(c.exe).filter((p) => !old.has(p.pid));
  const r = {
    say: c.say, heard: cap.finals[0]?.text ?? null, partials: cap.partials.length, partialTexts: cap.partials.map((p) => ({ ms: Math.round(p.at - spokenEnd), text: p.text })),
    earlyStarts: start.length, clause: start[0]?.clause, startVsSpeechEndMs: start[0] ? Math.round(start[0].at - spokenEnd) : null,
    finalVsSpeechEndMs: cap.finals[0] ? Math.round(cap.finals[0].at - spokenEnd) : null, savedMs: start[0] && cap.finals[0] ? Math.round(cap.finals[0].at - start[0].at) : null,
    opened: opened.length, openVsSpeechEndMs: opened[0] ? Math.round(opened[0].at - spokenEnd) : null, finalPlan: fin?.plan ?? null,
    replies: cap.results.map((x) => JSON.stringify(x.p).slice(0, 260)),
  };
  const bad = [];
  if (r.partials < 1) bad.push('no live words');
  if (!r.heard) bad.push('no final transcript');
  if (c.early && r.earlyStarts !== 1) bad.push(`${r.earlyStarts} early starts`);
  if (c.early && r.startVsSpeechEndMs > 0) bad.push('started after the sentence ended');
  if (!c.early && r.earlyStarts) bad.push('FALSE START');
  if (c.opens !== undefined && r.opened !== c.opens) bad.push(`opened ${r.opened}, expected ${c.opens}`);
  r.pass = !bad.length; r.why = bad.join('; ');
  report.push(r);
  console.log(`${r.pass ? 'PASS' : 'FAIL'}  ${c.say}${r.why ? '  -> ' + r.why : ''}`);
  console.log(`      heard: ${r.heard} | live updates ${r.partials} | early start ${r.startVsSpeechEndMs} ms, program ${r.openVsSpeechEndMs} ms, final ${r.finalVsSpeechEndMs} ms after the last word | ${r.finalPlan ?? 'no early plan'}`);
  for (const p of opened) { try { process.kill(p.pid); } catch { /* already closed */ } }
  await inv('stop_tts'); // live words are off while NEXUS speaks
  await sleep(4000); // the opener refuses a repeat launch within 8 s
}
await inv('settings_patch', { patch: { sttLiveCaptions: before.sttLiveCaptions, localSttOnly: before.localSttOnly, actWhileSpeaking: before.actWhileSpeaking ?? false } });
ws.close();
fs.writeFileSync(OUT, JSON.stringify(report, null, 2));
console.log(`\n${report.filter((r) => r.pass).length} of ${report.length} passed; report ${OUT}`);
process.exit(report.every((r) => r.pass) ? 0 : 1);
