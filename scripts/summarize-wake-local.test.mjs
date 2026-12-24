import assert from 'node:assert/strict';
import fs from 'node:fs';
import test from 'node:test';
import { args, best, collect, drops, NOW, report, table, truth, wakes } from './summarize-wake-local.mjs';

const at = (s) => `2026-12-24T10:00:${String(s).padStart(2, '0')}.000000Z  INFO `;
const cand = (s, word, voice, need = '0.500') => `${at(s)}[WAKE-LOCAL] mode=shadow prob=0.880 takes=10 word=${word} voice=${voice} need=${need} verdict=unsure`;
const woke = (s) => `${at(s)}verify: verified candidate → firing`;
const said = (s, words, intent = 'None') => `${at(s)}stt-capture: transcript = '${words}', intent = ${intent}`;
const dropped = (s) => `${at(s)}verify: transcript 'next week' rejected (stage-1 prob 0.880) → wake SUPPRESSED`;

test('what happened after each possible call', () => {
  const log = [
    cand(0, '0.900', '0.700'), woke(1), said(5, 'open notepad', 'Some("open_app")'),
    cand(10, '1.200', '0.600'), woke(11), said(18, ''),
    cand(20, '2.900', '0.100'), dropped(21),
    cand(30, '1.300', '0.650'), dropped(31), cand(35, '0.950', '0.700'), woke(36), said(40, 'play music'),
    cand(50, '1.000', '0.700'),
  ].join('\n');
  assert.deepEqual(collect(log).map((c) => c.outcome), ['used', 'nothing', 'dropped', 'retried', 'used', 'unknown']);
});

test('words much later, or from the talk key, are not taken for the answer to a wake', () => {
  const late = [cand(0, '1.000', '0.700'), woke(1), said(45, 'open notepad')].join('\n');
  assert.equal(collect(late)[0].outcome, 'nothing');
  const noWake = [cand(0, '2.900', '0.100'), dropped(1), said(4, 'open notepad')].join('\n');
  assert.equal(collect(noWake)[0].outcome, 'dropped');
});

test('coloured lines, missing scores and the older line without the needed score are read', () => {
  const [a] = collect(`\x1b[2m2026-12-24T10:00:00.1Z\x1b[0m \x1b[32m INFO\x1b[0m [WAKE-LOCAL] mode=shadow prob=0.880 takes=0 word=none voice=0.4 verdict=unsure`);
  assert.deepEqual([a.word, a.voice, a.need], [null, 0.4, null]);
  assert.equal(wakes(a, NOW) || drops(a, NOW), false);
});

test('unclear ones count only when the owner says so', () => {
  const c = { id: 3, outcome: 'dropped' };
  assert.equal(truth(c), null);
  assert.equal(truth(c, [3]), true);
  assert.equal(truth({ id: 4, outcome: 'used' }, [], [4]), false);
});

test('a pair with one false wake is never recommended', () => {
  const c = (word, voice, real) => ({ word, voice, need: 0.5, real });
  const known = [c(0.85, 0.7, true), c(0.95, 0.7, true), c(1.15, 0.7, true), c(1.05, 0.7, false), c(2.6, 0.2, false), c(2.6, 0.2, false), c(2.1, 0.2, true)];
  assert.deepEqual(best(table(known, 'wake'), 'wake'), { word: 1.0, margin: 0.15, right: 2, wrong: 0 });
  assert.deepEqual(best(table(known, 'drop'), 'drop'), { word: 2.5, margin: 0.2, right: 2, wrong: 0 });
  assert.equal(best(table([c(0.7, 0.9, false)], 'wake'), 'wake'), null);
});

test('the report never shows what was said, and says when there is too little', () => {
  const log = [cand(0, '0.900', '0.700'), woke(1), said(5, 'my secret plan'), cand(20, '2.900', '0.100'), dropped(21)].join('\n');
  const text = report(collect(log), [], [2]);
  assert.doesNotMatch(text, /secret|next week/);
  assert.match(text, /Judged on 1 real calls and 1 others/);
  assert.match(text, /Too little to decide on/);
  assert.match(report(collect(log)), /#2 .* dropped/);
});

test('command line', () => {
  assert.deepEqual(args(['a.log', '--real', '3,7', '--room', '4']), { files: ['a.log'], real: [3, 7], room: [4] });
  assert.throws(() => args(['a.log', '--real', 'x']));
  assert.throws(() => args(['a.log', '--real', '3', '--room', '3']), /both/);
});

test('the cut-offs and the log line are those of the app', () => {
  const rust = fs.readFileSync(new URL('../src-tauri/src/local_wake_check.rs', import.meta.url), 'utf8');
  const value = (name) => Number(rust.match(new RegExp(`pub const ${name}: f32 = ([\\d.]+);`))[1]);
  assert.deepEqual(NOW, { takeYes: value('TAKE_YES'), takeNo: value('TAKE_NO'), voiceYes: value('VOICE_YES_MARGIN'), voiceNo: value('VOICE_NO_MARGIN') });
  const sample = rust.match(/"(\[WAKE-LOCAL\] mode=shadow prob=0\.880[^"]*)"/)[1];
  assert.deepEqual([collect(sample)[0].word, collect(sample)[0].need], [0.123, 0.5]);
  const wake = fs.readFileSync(new URL('../src-tauri/src/wakeword_oww.rs', import.meta.url), 'utf8');
  for (const line of ['verify: verified candidate', "stt-capture: transcript = '{}', intent", 'wake SUPPRESSED']) assert.ok(wake.includes(line), line);
});
