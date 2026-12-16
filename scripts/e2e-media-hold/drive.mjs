// End-to-end test of "pause media while NEXUS speaks" (docs/features/211) against a RUNNING NEXUS.
//
// Needs: NEXUS started with WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9222 and its stdout in LOG;
// the test player (player.ps1) running. Speaks out loud and uses the real system volume and media controls.
//
//   node scripts/e2e-media-hold/drive.mjs   env: PORT (9222), LOG (e2e-nexus.log), OUT (report json)
import fs from 'node:fs';
import path from 'node:path';
import { spawn, spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const HERE = path.dirname(fileURLToPath(import.meta.url));
const PORT = Number(process.env.PORT || 9222);
const LOG = process.env.LOG || path.join(HERE, '..', '..', 'e2e-nexus.log');
const OUT = process.env.OUT || path.join(HERE, '..', '..', 'e2e-media-hold-report.json');
const OBS = path.join(process.env.TEMP || '.', `nexus-e2e-observer-${Date.now()}.txt`);
const PLAYER = /powershell/i;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const ps = (file, ...args) =>
  spawnSync('powershell.exe', ['-NoProfile', '-MTA', '-ExecutionPolicy', 'Bypass', '-File', path.join(HERE, file), ...args], { encoding: 'utf8' }).stdout.trim();

// ── CDP: call the app's own commands from the stage page ──
const list = await (await fetch(`http://127.0.0.1:${PORT}/json/list`)).json();
const stage = list.find((t) => t.url.includes('stage.html'));
if (!stage) { console.error('no stage page on port ' + PORT); process.exit(2); }
const ws = new WebSocket(stage.webSocketDebuggerUrl);
await new Promise((r) => (ws.onopen = r));
let seq = 0;
const pending = new Map();
ws.onmessage = (m) => { const d = JSON.parse(m.data); if (d.id && pending.has(d.id)) { pending.get(d.id)(d); pending.delete(d.id); } };
const cdp = (method, params) => new Promise((res) => { const i = ++seq; pending.set(i, res); ws.send(JSON.stringify({ id: i, method, params })); });
async function invoke(cmd, args = {}) {
  const r = await cdp('Runtime.evaluate', {
    expression: `window.__TAURI_INTERNALS__.invoke(${JSON.stringify(cmd)}, ${JSON.stringify(args)}).then(v => JSON.stringify(v ?? null)).catch(e => "ERR " + e)`,
    awaitPromise: true, returnByValue: true,
  });
  return String(r.result?.result?.value);
}

// ── evidence: app log and media-session timeline ──
const clean = (l) => l.replace(/\x1b\[[0-9;]*m/g, '');
const logLines = () => (fs.existsSync(LOG) ? fs.readFileSync(LOG, 'utf8').split('\n').map(clean) : []);
const observer = spawn('powershell.exe', ['-NoProfile', '-MTA', '-ExecutionPolicy', 'Bypass', '-File', path.join(HERE, 'observer.ps1'), '-Out', OBS], { stdio: 'ignore' });
function samples(from, to, match = PLAYER) {
  if (!fs.existsSync(OBS)) return [];
  return fs.readFileSync(OBS, 'utf8').split('\n').map((l) => l.trim().split('|')).filter((p) => p.length === 3)
    .map(([t, id, st]) => ({ t: Number(t), id, st })).filter((s) => s.t >= from && s.t <= to && match.test(s.id));
}
/** Collapse the player's samples into state segments: [{st, from, to}]. */
function segments(from, to, match) {
  const out = [];
  for (const s of samples(from, to, match)) {
    const last = out.at(-1);
    if (last && last.st === s.st) last.to = s.t; else out.push({ st: s.st, from: s.t, to: s.t });
  }
  return out;
}
const states = (segs) => segs.map((s) => s.st).join(' > ');

const results = [];
async function scenario(name, expect, run, check) {
  console.log(`\n=== ${name}`);
  const logFrom = logLines().length;
  const t0 = Date.now();
  const info = (await run()) || {};
  await sleep(info.settle ?? 3500); // past the 1.2 s restore delay
  const t1 = Date.now();
  const log = logLines().slice(logFrom).filter((l) => /\[MEDIA\]|\[VOL\]|\[TTS\] engine|tts: speaking|MAIN-CMD|media_player|ERROR|panicked/.test(l));
  const segs = segments(t0 - 200, t1);
  const brave = segments(t0 - 200, t1, /brave/i);
  const verdict = check({ segs, log, info, t0, t1, brave });
  const pass = verdict.every((v) => v.ok);
  results.push({ name, expect, pass, checks: verdict, player: states(segs), brave: states(brave), info: info.note, log: log.map((l) => l.replace(/^\S+Z\s+/, '').slice(0, 200)) });
  console.log(`  expect: ${expect}`);
  console.log(`  player: ${states(segs) || '(no samples)'}${brave.length ? `   brave: ${states(brave)}` : ''}`);
  for (const v of verdict) console.log(`  ${v.ok ? 'PASS' : 'FAIL'} ${v.what}`);
  for (const l of log.slice(0, 12)) console.log('  log: ' + l.replace(/^\S+Z\s+/, '').slice(0, 170));
  return pass;
}
const has = (log, re) => log.some((l) => re.test(l));
const idx = (log, re) => log.findIndex((l) => re.test(l));
const count = (log, re) => log.filter((l) => re.test(l)).length;
const ensure = async (want) => {
  for (let i = 0; i < 3; i++) {
    const cur = ps('ctl.ps1', 'list').split('\n').find((l) => PLAYER.test(l)) || '';
    if (cur.includes(want)) return;
    ps('ctl.ps1', want === 'Playing' ? 'play' : 'pause');
    await sleep(700);
  }
};
// A spoken turn carries a capture session; without one NEXUS leaves local commands to the frontend's legacy executor.
let turnSeq = 0;
const voiceTurn = () => ({ session: 900_000 + Date.now() % 100_000 + ++turnSeq });
const speak = (text, requestId) => invoke('speak_text', { text, requestId: requestId ?? `e2e_${Date.now()}` });

// ── setup ──
const braveBefore = ps('ctl.ps1', 'list').split('\n').find((l) => /brave/i.test(l)) || '';
if (/Playing/.test(braveBefore)) { ps('ctl.ps1', 'pause', '-Match', 'Brave'); console.log('paused the Brave media for the test (resumed at the end)'); }
await ensure('Playing');
await sleep(1500);
const settingsBefore = JSON.parse((await invoke('get_settings')).replace(/^ERR.*/, '{}'));
console.log(`settings: pauseMediaWhileSpeaking=${settingsBefore.pauseMediaWhileSpeaking} ttsVolume=${settingsBefore.ttsVolume}`);

// 1. A proactive line while media plays (the user's main case).
await scenario('1 proactive alert while media plays', 'pause > speak > resume; pause before volume up, volume back before resume',
  async () => { await speak('Heads up sir, the build failed in the selftest repository. I have the details ready when you are.'); },
  ({ segs, log }) => [
    { what: 'player went Playing > Paused > Playing', ok: states(segs) === 'Playing > Paused > Playing' },
    { what: 'pause logged before the volume was raised', ok: idx(log, /\[MEDIA\] paused 'powershell/) >= 0 && idx(log, /\[MEDIA\] paused 'powershell/) < idx(log, /\[VOL\] saved original/) },
    { what: 'volume restored before the media resumed', ok: idx(log, /\[VOL\] restoring/) >= 0 && idx(log, /\[VOL\] restoring/) < idx(log, /\[MEDIA\] resumed 'powershell/) },
    { what: 'every other player NEXUS paused came back too (or was left by a rule)', ok: count(log, /\[MEDIA\] paused '(?!powershell)/) === count(log, /\[MEDIA\] (resumed '(?!powershell)|you (switched|played))/) },
  ]);

// 2. Two lines back to back (ack then answer): one pause, one resume.
await scenario('2 ack then answer back to back', 'one pause and one resume for both lines',
  async () => { await speak('On it, sir.'); await speak('Here is the answer: Paris is the capital of France.'); },
  ({ segs, log }) => [
    { what: 'player went Playing > Paused > Playing (no flicker between lines)', ok: states(segs) === 'Playing > Paused > Playing' },
    { what: 'exactly one pause and one resume logged', ok: count(log, /\[MEDIA\] paused 'powershell/) === 1 && count(log, /\[MEDIA\] resumed 'powershell/) === 1 },
  ]);

// 3. A real question through the orchestrator (ack + answer from the AI).
await scenario('3 real question turn', 'paused while NEXUS answers, playing again after',
  async () => { const r = await invoke('orchestrator_process', { transcript: 'what is the capital of japan', dialogContext: null, turnContext: null }); return { settle: 14000, note: r.slice(0, 120) }; },
  ({ segs, log }) => [
    { what: 'NEXUS spoke', ok: has(log, /tts: speaking/) },
    { what: 'player was paused while NEXUS spoke', ok: segs.some((s) => s.st === 'Paused') },
    { what: 'player is playing again at the end', ok: segs.at(-1)?.st === 'Playing' },
  ]);

// 4. Media already paused: stays paused.
await ensure('Paused'); await sleep(800);
await scenario('4 media already paused', 'stays paused, NEXUS does not start it',
  async () => { await speak('Just a quick note, sir, nothing urgent.'); },
  ({ segs, log }) => [
    { what: 'player stayed Paused', ok: states(segs) === 'Paused' },
    { what: 'the paused test player was not resumed', ok: !has(log, /\[MEDIA\] resumed 'powershell/) },
  ]);

// 5. Setting off: media keeps playing.
await ensure('Playing'); await sleep(800);
await invoke('settings_patch', { patch: { pauseMediaWhileSpeaking: false } });
await scenario('5 setting off', 'media keeps playing, only the volume changes',
  async () => { await speak('Testing with the pause setting turned off, sir.'); },
  ({ segs, log }) => [
    { what: 'player stayed Playing', ok: states(segs) === 'Playing' },
    { what: 'no pause logged', ok: !has(log, /\[MEDIA\] paused/) },
    { what: 'volume still changed for speech', ok: has(log, /\[VOL\] saved original/) },
  ]);
await invoke('settings_patch', { patch: { pauseMediaWhileSpeaking: true } });

// 6. Speech volume feature off (ttsVolume 0): still pauses, volume untouched.
await invoke('settings_patch', { patch: { ttsVolume: 0 } });
await scenario('6 speech volume set to 0', 'still pauses and resumes; volume never touched',
  async () => { await speak('Testing with the speech volume feature turned off, sir.'); },
  ({ segs, log }) => [
    { what: 'player went Playing > Paused > Playing', ok: states(segs) === 'Playing > Paused > Playing' },
    { what: 'volume not touched', ok: !has(log, /\[VOL\] (saved original|restoring)/) },
  ]);
await invoke('settings_patch', { patch: { ttsVolume: settingsBefore.ttsVolume ?? 75 } });

// 7. Interrupt (stop) mid-sentence: media comes back after the grace delay.
await scenario('7 stop NEXUS mid-sentence', 'media resumes shortly after the stop',
  async () => {
    const long = speak('This is a deliberately long sentence so that it can be interrupted half way through, sir, and then we check that your video comes back on its own after the short grace period instead of staying paused forever.');
    await sleep(2500);
    await invoke('stop_tts');
    const stopAt = Date.now();
    await long;
    return { note: `stopped at ${stopAt}`, stopAt };
  },
  ({ segs, info }) => {
    const back = segs.find((s, i) => i > 0 && s.st === 'Playing');
    const delay = back ? back.from - info.stopAt : null;
    return [
      { what: 'player went Playing > Paused > Playing', ok: states(segs) === 'Playing > Paused > Playing' },
      { what: `resumed within 3 s of the stop (${delay} ms)`, ok: delay !== null && delay < 3000 },
    ];
  });

// 8. "pause the music" while it plays: it must end paused and stay paused after the reply.
await ensure('Playing'); await sleep(800);
ps('ctl.ps1', 'pause', '-Match', 'Brave'); await sleep(500);
await scenario('8 voice command: pause the music', 'ends paused; the reply does not resume it',
  async () => { const r = await invoke('orchestrator_process', { transcript: 'pause the music', dialogContext: null, turnContext: voiceTurn() }); return { settle: 8000, note: r.slice(0, 120) }; },
  ({ segs, log }) => [
    { what: 'player ends Paused', ok: segs.at(-1)?.st === 'Paused' },
    { what: 'NEXUS did not resume it', ok: !has(log, /\[MEDIA\] resumed 'powershell/) },
  ]);

// 9. "resume the music" while paused: it must end playing; the reply must not pause it again.
await ensure('Paused'); await sleep(800);
ps('ctl.ps1', 'pause', '-Match', 'Brave'); await sleep(500);
await scenario('9 voice command: resume the music', 'ends playing; the reply does not pause it',
  async () => { const r = await invoke('orchestrator_process', { transcript: 'resume the music', dialogContext: null, turnContext: voiceTurn() }); return { settle: 8000, note: r.slice(0, 120) }; },
  ({ segs, log }) => [
    { what: 'player ends Playing', ok: segs.at(-1)?.st === 'Playing' },
    { what: 'reply did not pause it', ok: !has(log, /\[MEDIA\] paused 'powershell/) },
  ]);

// 10. You press play while NEXUS talks: it keeps playing, is not paused again, and is not touched at the end.
await ensure('Playing'); await sleep(800);
await scenario('10 you press play during speech', 'stays playing; NEXUS never pauses it again or flips it',
  async () => {
    const long = speak('Here is a longer update so you have time to press play yourself while I am still talking, sir. I will keep going for a few more seconds, and then I will stop.');
    await sleep(1800); ps('ctl.ps1', 'play');
    await long;
  },
  ({ segs, log }) => [
    { what: 'player went Playing > Paused > Playing and ends Playing', ok: states(segs) === 'Playing > Paused > Playing' },
    { what: 'NEXUS noticed you took it over', ok: has(log, /you played 'powershell/) },
    { what: 'paused only once', ok: count(log, /\[MEDIA\] paused 'powershell/) === 1 },
  ]);

// 11. You press play and then pause again while NEXUS talks: it must stay paused (not the opposite state).
await ensure('Playing'); await sleep(800);
await scenario('11 you play then pause during speech', 'ends paused; NEXUS does not start it again',
  async () => {
    const long = speak('One more longer update, sir, so you can press play and then pause again before I finish speaking this sentence, and nothing should change after that.');
    await sleep(1800); ps('ctl.ps1', 'play');
    await sleep(1500); ps('ctl.ps1', 'pause');
    await long;
  },
  ({ segs, log }) => [
    { what: 'player ends Paused', ok: segs.at(-1)?.st === 'Paused' },
    { what: 'NEXUS did not resume it', ok: !has(log, /\[MEDIA\] resumed 'powershell/) },
  ]);

// 12. You switch to another window while NEXUS talks: a background player still comes back.
await ensure('Playing'); await sleep(800);
await scenario('12 you switch window during speech (background player)', 'background player still resumes',
  async () => {
    const long = speak('Claude needs your attention, sir. It is waiting for your answer in the terminal.');
    await sleep(1200);
    const np = spawn('notepad.exe', [], { stdio: 'ignore' }); // takes the foreground, like you switching windows
    await long;
    await sleep(2500);
    try { process.kill(np.pid); } catch {}
  },
  ({ segs, log }) => [
    { what: 'background player resumed', ok: segs.at(-1)?.st === 'Playing' && has(log, /\[MEDIA\] resumed 'powershell/) },
    { what: 'it was not treated as the video in front', ok: !has(log, /leaving 'powershell/) },
  ]);

// ── teardown ──
const settingsAfter = JSON.parse((await invoke('get_settings')).replace(/^ERR.*/, '{}'));
observer.kill();
if (/Playing/.test(braveBefore)) ps('ctl.ps1', 'play', '-Match', 'Brave');
ws.close();
const passed = results.filter((r) => r.pass).length;
console.log(`\n${passed}/${results.length} scenarios passed. settings after: pauseMediaWhileSpeaking=${settingsAfter.pauseMediaWhileSpeaking} ttsVolume=${settingsAfter.ttsVolume}`);
fs.writeFileSync(OUT, JSON.stringify({ when: new Date().toISOString(), passed, total: results.length, settingsBefore: { pause: settingsBefore.pauseMediaWhileSpeaking, vol: settingsBefore.ttsVolume }, settingsAfter: { pause: settingsAfter.pauseMediaWhileSpeaking, vol: settingsAfter.ttsVolume }, results }, null, 1));
process.exit(passed === results.length ? 0 : 1);
