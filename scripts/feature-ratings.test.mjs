import test from 'node:test';
import assert from 'node:assert/strict';
import { load, applyRating, renderMarkdown, exportRows, TESTS_ONLY_CAP } from './feature-ratings.mjs';

const doc = () => ({ updated: '2026-12-01', features: [
  { feature: 'Alpha voice', area: 'A', stars: 2.5, evidence: 'tests', tests: 10, note: '', lastTested: '2026-12-01', history: [{ date: '2026-12-01', from: null, to: 2.5, evidence: 'tests', what: 'first' }] },
  { feature: 'Alpha text', area: 'A', stars: 3, evidence: 'live', tests: 5, note: '', lastTested: '2026-12-01', history: [{ date: '2026-12-01', from: null, to: 3, evidence: 'live', what: 'first' }] },
  { feature: 'Beta', area: 'B', stars: null, evidence: 'none', tests: 0, note: '', history: [] },
] });

test('a re-rating logs its date, the star change and how it improved', () => {
  const d = applyRating(doc(), 'alpha voice', { stars: '3.5', evidence: 'live', what: 'fixed the crash', saw: 'ran clean', date: '2026-12-06' });
  const f = d.features[0];
  assert.equal(f.stars, 3.5);
  assert.equal(f.lastTested, '2026-12-06');
  assert.deepEqual(f.history.at(-1), { date: '2026-12-06', from: 2.5, to: 3.5, evidence: 'live', what: 'fixed the crash', saw: 'ran clean' });
  const md = renderMarkdown(d);
  assert.match(md, /\*\*2026-12-06\*\* Alpha voice: 2\.5 to 3\.5 \(run live\)\. fixed the crash Saw: ran clean/);
  assert.match(md, /Last updated 2026-12-06/);
});

test('tests alone can never earn more than the cap, so a good rating has to be run live', () => {
  assert.throws(() => applyRating(doc(), 'alpha voice', { stars: '4', evidence: 'tests', what: 'x', date: '2026-12-06' }), /run it live/);
  applyRating(doc(), 'alpha voice', { stars: String(TESTS_ONLY_CAP), evidence: 'tests', what: 'x', date: '2026-12-06' });
});

test('bad input is refused and nothing is half written', () => {
  const d = doc();
  assert.throws(() => applyRating(d, 'alpha', { stars: '3', evidence: 'live', what: 'x', date: '2026-12-06' }), /matches 2 features/);
  assert.throws(() => applyRating(d, 'nothing', { stars: '3', evidence: 'live', what: 'x', date: '2026-12-06' }), /no feature matches/);
  assert.throws(() => applyRating(d, 'beta', { stars: '3', evidence: 'live', what: '', date: '2026-12-06' }), /say what changed/);
  assert.throws(() => applyRating(d, 'beta', { stars: '3.3', evidence: 'live', what: 'x', date: '2026-12-06' }), /steps of 0\.5/);
  assert.throws(() => applyRating(d, 'beta', { stars: '3', evidence: 'live', what: 'x', date: '6 Dec' }), /YYYY-MM-DD/);
  assert.throws(() => applyRating(d, 'beta', { stars: '3', evidence: 'rumour', what: 'x', date: '2026-12-06' }), /evidence must be/);
  assert.equal(d.features[2].history.length, 0);
});

test('the page rows carry the first rating, the last change and its date', () => {
  const d = applyRating(doc(), 'alpha voice', { stars: '3.5', evidence: 'live', what: 'fixed', date: '2026-12-06' });
  const row = exportRows(d).find((r) => r.feature === 'Alpha voice');
  assert.equal(row.before, 2.5);
  assert.equal(row.stars, 3.5);
  assert.equal(row.lastTested, '2026-12-06');
  assert.match(row.lastChange, /^2026-12-06: 2\.5 to 3\.5\. fixed/);
  assert.equal(row.changes, 2);
});

test('the real record is consistent: a first rating for every feature and the latest entry matches the stars', () => {
  const real = load();
  assert.ok(real.features.length >= 60);
  for (const f of real.features) {
    assert.ok(f.history.length >= 1, f.feature);
    assert.equal(f.history.at(-1).to, f.stars, `${f.feature}: the last history entry must end at the current stars`);
    assert.ok(/^\d{4}-\d{2}-\d{2}$/.test(f.history.at(-1).date), f.feature);
    if (f.evidence === 'tests') assert.ok(f.stars <= TESTS_ONLY_CAP, `${f.feature}: tests alone cap at ${TESTS_ONLY_CAP}`);
  }
});
