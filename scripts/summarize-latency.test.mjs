import assert from 'node:assert/strict';
import fs from 'node:fs';
import test from 'node:test';
import { collect, pick, report } from './summarize-latency.mjs';

test('each kind of line lands in its own group', () => {
  const g = collect([
    '2026-12-22 [LAT] endwait 240ms | stt 300ms | hop 20ms | parse 10ms | answer 600ms | tts 200ms | total 1370ms | mem 6ms',
    '[LAT] endwait 400ms | stt 310ms | parse 40ms | answer 500ms | tts 90ms | total 1340ms | streamed',
    '[LAT] endwait 320ms | stt 280ms | hop 15ms | parse 12ms | tts 60ms | total 687ms\r',
    '[LAT-ACT] open_app confirmed | endwait 240ms | stt 300ms | parse 10ms | act 400ms | total 950ms',
    '[LAT-ACT] open_app unconfirmed | total 9000ms',
    '[LAT-WAKE] checked | total 480ms',
    '[LAT-OUT] early | output 42ms | stage 61ms | held 3ms',
    '[LAT] nothing useful',
  ].join('\n'));
  assert.deepEqual([...g.keys()], ['cloud answer', 'cloud answer (streamed)', 'spoken reply', 'open_app', 'wake (checked)', 'voice start (early)']);
  assert.equal(g.get('cloud answer').rows[0].hop, 20);
  assert.equal(g.get('spoken reply').rows[0].total, 687);
  assert.deepEqual([g.get('open_app').rows.length, g.get('open_app').unconfirmed], [1, 1]);
  const text = report(g);
  assert.match(text, /open_app: 1 timed, 1 unconfirmed/);
  assert.match(text, /held\s+3\s+3\s+3/);
  assert.match(text, /hop\s+20\s+20\s+20/);
  assert.doesNotMatch(text, /9000/);
});

test('percentiles', () => {
  const v = Array.from({ length: 20 }, (_, i) => i + 1);
  assert.deepEqual([pick(v, 0.5), pick(v, 0.9), pick(v, 0.95)], [10, 18, 19]);
  assert.equal(pick([], 0.5), undefined);
});

test('every stage the app prints has a row in the table', () => {
  const rust = fs.readFileSync(new URL('../src-tauri/src/latency.rs', import.meta.url), 'utf8').split('#[cfg(test)]')[0];
  const labels = new Set([...rust.matchAll(/\("(\w+)", t\.\w+\)/g)].map((m) => m[1]));
  assert.ok(labels.has('hop') && labels.size >= 5);
  const table = report(collect(`[LAT] ${[...labels].map((l) => `${l} 1ms`).join(' | ')} | total 9ms`));
  for (const l of labels) assert.match(table, new RegExp(`^${l} `, 'm'));
});
