// Live test of the talk key (hold Ctrl+Space / Copilot and talk) and of "type for me", in the isolated copy of NEXUS on its
// hidden desktop: real key handling, real recording code, real speech engine, real screen code. Stand-ins (debug builds
// only, see src-tauri/src/debug_mic.rs): speech comes from WAV files, key presses from files, and the typed words go to a
// file, because a hidden desktop has no keyboard and no text box.
//
//   $env:NEXUS_FAKE_MIC_DIR / NEXUS_FAKE_TEXT_BOX set, then scripts/run-isolated-test.ps1, then (with LOG set too)
//   node scripts/test-talk-key.mjs <folder with the speech wavs> [scenario ...]
// Speech (16 kHz mono 16 bit, scripts/make-test-speech.ps1): a.wav "The garden gate was painted green last summer."
// b.wav "We walked along the river until it got dark." l00.wav .. l11.wav: see LONG_WORDS.
import fs from 'node:fs';
import path from 'node:path';

const MIC = process.env.NEXUS_FAKE_MIC_DIR;
const BOX = process.env.NEXUS_FAKE_TEXT_BOX;
const LOG = process.env.LOG;
const PORT = Number(process.env.PORT || 9333);
const [speechDir, ...only] = process.argv.slice(2);
const RATE = 16000;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

const read = (n) => {
  const b = fs.readFileSync(path.join(speechDir, `${n}.wav`));
  return b.subarray(b.indexOf('data') + 8);
};
const quiet = (ms) => {
  const b = Buffer.alloc(Math.round((ms * RATE) / 1000) * 2);
  for (let i = 0; i < b.length; i += 2) b.writeInt16LE(Math.round((Math.random() - 0.5) * 40), i);
  return b;
};
const msOf = (pcm) => pcm.length / 2 / (RATE / 1000);
let n = 0;
function say(...parts) {
  const pcm = Buffer.concat(parts);
  const h = Buffer.alloc(44);
  h.write('RIFF', 0);
  h.writeUInt32LE(36 + pcm.length, 4);
  h.write('WAVEfmt ', 8);
  h.writeUInt32LE(16, 16);
  h.writeUInt16LE(1, 20);
  h.writeUInt16LE(1, 22);
  h.writeUInt32LE(RATE, 24);
  h.writeUInt32LE(RATE * 2, 28);
  h.writeUInt16LE(2, 32);
  h.writeUInt16LE(16, 34);
  h.write('data', 36);
  h.writeUInt32LE(pcm.length, 40);
  const tmp = path.join(MIC, `s${String(++n).padStart(4, '0')}.part`);
  fs.writeFileSync(tmp, Buffer.concat([h, pcm]));
  fs.renameSync(tmp, tmp.replace('.part', '.wav'));
  return msOf(pcm);
}
const key = (what) => fs.writeFileSync(path.join(MIC, `k${String(++n).padStart(4, '0')}.${what}`), '');
const down = () => key('keydown');
const up = () => key('keyup');
const box = () => (fs.existsSync(BOX) ? fs.readFileSync(BOX, 'utf8') : '').split('\n').filter(Boolean);
const log = () => fs.readFileSync(LOG, 'utf8').replace(/\x1b\[[0-9;]*m/g, '');
async function until(ok, ms) {
  const end = Date.now() + ms;
  while (Date.now() < end) {
    if (ok()) return true;
    await sleep(100);
  }
  return false;
}

async function turn(text) {
  const pages = await (await fetch(`http://127.0.0.1:${PORT}/json/list`)).json();
  const ws = new WebSocket(pages.find((t) => t.url.includes('stage.html')).webSocketDebuggerUrl);
  await new Promise((r) => (ws.onopen = r));
  const args = JSON.stringify({ transcript: text });
  const js = `window.__TAURI_INTERNALS__.invoke('orchestrator_process', ${args}).then(r => JSON.stringify(r), e => 'ERR ' + e)`;
  const out = await new Promise((r) => {
    ws.onmessage = (m) => r(JSON.parse(m.data));
    ws.send(JSON.stringify({ id: 1, method: 'Runtime.evaluate', params: { expression: js, awaitPromise: true } }));
  });
  ws.close();
  return out.result?.result?.value;
}

const has = (text, ...words) => words.every((w) => text.toLowerCase().includes(w));
// one word of each sentence l00.wav .. l11.wav (all different: speech engines collapse a sentence said again and again)
const LONG_WORDS = ['baker', 'bicycle', 'ducks', 'train', 'chair', 'whales', 'library', 'tomatoes', 'boat', 'doctor', 'kitchen', 'castle'];
const scenarios = {
  // the user stops to think for 30 s with the key down
  async think() {
    down();
    await sleep(500);
    const ms = say(read('a'), quiet(30_000), read('b'), quiet(400));
    await sleep(ms + 600);
    const early = box().length;
    up();
    await until(() => box().length > 0, 60_000);
    const t = box().join(' ');
    return [early === 0 && has(t, 'garden', 'river'), `typed before release: ${early}; "${t}"`];
  },
  // the key bounces for 110 ms in the middle (log 2026-12-20 10:42:06)
  async bounce() {
    down();
    await sleep(500);
    const ms = say(read('a'), quiet(1500), read('b'), quiet(400));
    const first = msOf(read('a')) + 900;
    await sleep(first);
    up();
    await sleep(110);
    down();
    await sleep(ms - first + 600);
    up();
    await until(() => box().length > 0, 60_000);
    await sleep(1500);
    const t = box();
    return [t.length === 1 && has(t[0], 'garden', 'river'), JSON.stringify(t)];
  },
  // a real release and a new hold right after it: two sentences, both typed, in order
  async again() {
    down();
    await sleep(500);
    await sleep(say(read('a'), quiet(300)) + 300);
    up();
    await sleep(350);
    down();
    await sleep(400);
    await sleep(say(read('b'), quiet(300)) + 300);
    up();
    await until(() => box().length >= 2, 90_000);
    const t = box();
    return [t.length === 2 && has(t[0], 'garden') && has(t[1], 'river'), JSON.stringify(t)];
  },
  // well past the old 60 s limit
  async long() {
    down();
    await sleep(500);
    const parts = [];
    for (let i = 0; i < 12; i++) parts.push(read(`l${String(i).padStart(2, '0')}`), quiet(i % 3 === 2 ? 9000 : 4000));
    const ms = say(...parts);
    await sleep(ms + 600);
    const early = box().length;
    up();
    await until(() => box().length > 0, 120_000);
    const t = box().join(' ').toLowerCase();
    const at = LONG_WORDS.map((w) => t.indexOf(w));
    const ok = early === 0 && at.every((p, i) => p >= 0 && (i === 0 || p > at[i - 1]));
    return [ok, `${Math.round(ms / 1000)} s held, early ${early}, in order ${at.join(' ')}; "${t}"`];
  },
  // tap (listening), then a press that cancels, kept down and talked into
  async cancelhold() {
    down();
    await sleep(60);
    up();
    await sleep(1500);
    down();
    await sleep(1300);
    await sleep(say(read('b'), quiet(400)) + 500);
    up();
    await until(() => box().length > 0, 60_000);
    return [has(box().join(' '), 'river'), JSON.stringify(box())];
  },
  // after typing, an ordinary tap is a spoken command again: silence ends it and nothing is typed
  async tapcommand() {
    const from = log().length;
    down();
    await sleep(60);
    up();
    await sleep(700);
    say(read('q'), quiet(3000));
    const routed = await until(() => /\[MAIN-CMD\].*capital of france/i.test(log().slice(from)), 30_000);
    const ended = /stopping \(total=.*speech=true/.test(log().slice(from));
    await sleep(9000);
    return [routed && ended && box().length === 0, `routed as a command: ${routed}, ended on silence: ${ended}, typed: ${box().length}`];
  },
  // the user's own cancel (a second press) while listening still works: nothing is run or typed
  async tapcancel() {
    const from = log().length;
    down();
    await sleep(60);
    up();
    await sleep(1800);
    down();
    await sleep(60);
    up();
    await sleep(2500);
    const l = log().slice(from);
    const cancelled = /CANCELING/.test(l) && /stt-capture: aborted \(was_capturing=true/.test(l);
    return [cancelled && !/\[MAIN-CMD\]/.test(l) && box().length === 0, `cancelled: ${cancelled}, typed: ${box().length}`];
  },
  // a hold with nothing said types nothing, and the next sentence is fine
  async emptyhold() {
    down();
    await sleep(300);
    say(quiet(2500));
    await sleep(2600);
    up();
    await sleep(6000);
    const none = box().length;
    down();
    await sleep(500);
    await sleep(say(read('a'), quiet(300)) + 300);
    up();
    await until(() => box().length > 0, 60_000);
    return [none === 0 && has(box().join(' '), 'garden'), `after the empty hold: ${none}; then ${JSON.stringify(box())}`];
  },
  // ten quick sentences in a row: none lost, none doubled, in order
  async tenholds() {
    for (let i = 0; i < 10; i++) {
      down();
      await sleep(450);
      await sleep(say(read(`l${String(i).padStart(2, '0')}`), quiet(250)) + 250);
      up();
      await sleep(400 + (i % 3) * 500);
    }
    await until(() => box().length >= 10, 120_000);
    await sleep(2000);
    const t = box();
    return [t.length === 10 && t.every((l, i) => has(l, LONG_WORDS[i])), `${t.length} sentences; ${JSON.stringify(t)}`];
  },
  // the two sentences from the owner's log, and others: each must start Ghostwriter
  async typeforme() {
    const bad = [];
    const asked = ['Pipe for me.', 'Typed for me.', 'Can you type for me?', 'open ghost rider', 'help me type', 'can you do some typing for me in this box'];
    for (const t of asked) {
      const from = log().length;
      const r = await turn(t);
      const on = await until(() => log().slice(from).includes('hands-free typing started'), 8000);
      await turn('stop typing');
      await until(() => log().slice(from).includes('hands-free typing ended'), 5000);
      console.log(`    ${on ? 'ok ' : 'NO '} ${t}${on ? '' : `  ${r}`}`);
      if (!on) bad.push(t);
      await sleep(2500);
    }
    return [bad.length === 0, bad.length ? `did not start: ${bad}` : 'all started'];
  },
  // hands-free typing outlives 45 quiet seconds (it used to end after 30)
  async handsfree() {
    await turn('type for me');
    await sleep(7000);
    await sleep(say(read('a'), quiet(45_000)));
    await sleep(say(read('b'), quiet(2500)) + 8000);
    const t = box();
    await turn('stop typing');
    return [has(t.join(' '), 'garden', 'river'), JSON.stringify(t)];
  },
};

// Needs the copy started WITHOUT NEXUS_FAKE_TEXT_BOX: no text box anywhere, so a hold is a command.
const heldCommand = async () => {
  const from = log().length;
  down();
  await sleep(500);
  const ms = say(read('q'), quiet(15_000), quiet(400));
  await sleep(ms);
  const early = /\[MAIN-CMD\]/.test(log().slice(from));
  up();
  const routed = await until(() => /\[MAIN-CMD\].*capital of france/i.test(log().slice(from)), 30_000);
  await sleep(8000);
  return [!early && routed, `before the release: ${early}, routed as a command after it: ${routed}`];
};

let failed = 0;
if (only[0] === 'heldcommand') scenarios.heldcommand = heldCommand;
for (const name of only.length ? only : Object.keys(scenarios)) {
  fs.rmSync(BOX, { force: true });
  const from = log().length;
  const [ok, saw] = await scenarios[name]();
  console.log(`${ok ? 'PASS' : 'FAIL'} ${name}: ${saw}`);
  if (!ok) {
    failed++;
    const shown = log().slice(from).split('\n').filter((l) => /hotkey|stt-capture|\[TYPE\]|FAKE-MIC|stt:|ERROR/.test(l));
    console.log(shown.slice(-40).join('\n'));
  }
  await sleep(3000);
}
process.exit(failed ? 1 : 0);
