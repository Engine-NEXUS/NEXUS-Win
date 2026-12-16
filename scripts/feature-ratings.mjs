#!/usr/bin/env node
// The living record of how good each NEXUS feature really is, with the evidence behind every rating and a dated history of
// every improvement. Data: docs/testing/feature-ratings.json. Readable table: docs/testing/feature-ratings.md (regenerated).
//
//   node scripts/feature-ratings.mjs set "<feature>" --stars 3.5 --evidence live --what "how it improved or what was seen"
//                                     [--date 2026-12-06] [--saw "what the live run showed"] [--tests 120]
//   node scripts/feature-ratings.mjs report            rewrite the markdown from the data
//   node scripts/feature-ratings.mjs list [text]       print the features (optionally filtered)
//   node scripts/feature-ratings.mjs export <file>     rows for the ratings page (stars, before, last tested, last change)
//
// Evidence: "used" = seen working in the owner's real logs; "live" = run through the real app or the real OS by a person or a
// script on the current code; "tests" = automated tests only (a rating then cannot exceed 3 stars); "none" = cannot be tested here.
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
export const DATA = path.join(ROOT, 'docs', 'testing', 'feature-ratings.json');
export const MD = path.join(ROOT, 'docs', 'testing', 'feature-ratings.md');
export const EVIDENCE = ['used', 'live', 'tests', 'none'];
export const TESTS_ONLY_CAP = 3;

export function load(file = DATA) { return JSON.parse(fs.readFileSync(file, 'utf8')); }
export function save(doc, file = DATA) { fs.writeFileSync(file, JSON.stringify(doc, null, 1) + '\n'); }

export function findFeature(doc, text) {
  const t = text.toLowerCase();
  const hits = doc.features.filter((f) => f.feature.toLowerCase().includes(t));
  if (hits.length !== 1) throw new Error(hits.length ? `"${text}" matches ${hits.length} features: ${hits.map((h) => h.feature).join('; ')}` : `no feature matches "${text}"`);
  return hits[0];
}

// One re-rating. Pure apart from the clock: returns the new document.
export function applyRating(doc, text, { stars, evidence, what, saw, date, tests }) {
  if (!what || !what.trim()) throw new Error('say what changed or what was seen (--what)');
  if (!/^\d{4}-\d{2}-\d{2}$/.test(date)) throw new Error('date must be YYYY-MM-DD');
  const f = findFeature(doc, text);
  const ev = evidence ?? f.evidence;
  if (!EVIDENCE.includes(ev)) throw new Error(`evidence must be one of ${EVIDENCE.join(', ')}`);
  const to = stars === undefined ? f.stars : Number(stars);
  if (to !== null && (Number.isNaN(to) || to < 0 || to > 5 || (to * 2) % 1 !== 0)) throw new Error('stars is 0 to 5 in steps of 0.5');
  if (ev === 'tests' && to !== null && to > TESTS_ONLY_CAP) throw new Error(`tests alone cannot earn more than ${TESTS_ONLY_CAP} stars: run it live and use --evidence live`);
  const entry = { date, from: f.stars, to, evidence: ev, what: what.trim(), ...(saw ? { saw: saw.trim() } : {}) };
  f.history.push(entry);
  f.stars = to;
  f.evidence = ev;
  f.lastTested = date;
  if (saw) f.note = saw.trim();
  if (tests !== undefined) f.tests = Number(tests);
  doc.updated = date;
  return doc;
}

const star = (s) => (s == null ? 'not rated' : `${s.toFixed(1)}`);
const EVNAME = { used: 'seen in real use', live: 'run live', tests: 'tests only', none: 'not testable here' };

export function renderMarkdown(doc) {
  const rated = doc.features.filter((f) => f.stars != null);
  const avg = rated.reduce((a, f) => a + f.stars, 0) / rated.length;
  const order = [...doc.features].sort((a, b) => (b.stars ?? -1) - (a.stars ?? -1) || b.tests - a.tests);
  const out = [];
  out.push('# NEXUS feature ratings', '');
  out.push(`Last updated ${doc.updated}. ${doc.features.length} features, ${rated.length} rated, average ${avg.toFixed(2)} of 5.`, '');
  out.push('A rating rests on evidence: a feature **seen working in real use** or **run live** can reach 5 stars; one with **only automated tests** is capped at 3. Every change is logged below with its date and how it improved. Regenerate with `node scripts/feature-ratings.mjs report`; add a re-rating with `set`.', '');
  const count = (k) => doc.features.filter((f) => f.evidence === k).length;
  out.push(`Evidence now: ${count('used')} seen in real use, ${count('live')} run live, ${count('tests')} tests only, ${count('none')} not testable here.`, '');
  out.push('## All features, best first', '');
  out.push('| # | Feature | Stars | Evidence | Last tested | Last change |', '|---|---|---|---|---|---|');
  order.forEach((f, i) => {
    const h = f.history[f.history.length - 1];
    const last = h ? `${h.date}: ${h.from == null ? 'first rating' : star(h.from) + ' to ' + star(h.to)}, ${h.what}` : '';
    out.push(`| ${f.stars == null ? '' : i + 1} | ${f.feature} | ${star(f.stars)} | ${EVNAME[f.evidence]} | ${f.lastTested ?? ''} | ${last.replace(/\|/g, '/')} |`);
  });
  out.push('', '## Change log, newest first', '');
  const log = doc.features.flatMap((f) => f.history.map((h) => ({ ...h, feature: f.feature })));
  log.sort((a, b) => b.date.localeCompare(a.date));
  for (const h of log) {
    const moved = h.from == null ? 'first rated ' + star(h.to) : h.from === h.to ? `stayed ${star(h.to)}` : `${star(h.from)} to ${star(h.to)}`;
    out.push(`- **${h.date}** ${h.feature}: ${moved} (${EVNAME[h.evidence]}). ${h.what}${h.saw ? ` Saw: ${h.saw}` : ''}`);
  }
  out.push('');
  return out.join('\n');
}

export function exportRows(doc) {
  const order = [...doc.features].sort((a, b) => (b.stars ?? -1) - (a.stars ?? -1) || b.tests - a.tests);
  return order.map((f, i) => {
    const h = f.history[f.history.length - 1];
    const first = f.history[0];
    return { feature: f.feature.replace(/\s*\(.*$/, '').replace(/\s*\+.*$/, '').trim(), area: f.area, stars: f.stars, before: first && first.from != null ? first.from : (first ? first.to : null),
      evidence: f.evidence, tests: f.tests, note: f.note, lastTested: f.lastTested ?? '', lastChange: h ? `${h.date}: ${h.from == null ? 'first rating' : star(h.from) + ' to ' + star(h.to)}. ${h.what}` : '', changes: f.history.length, rank: f.stars == null ? null : i + 1 };
  });
}

function args(argv) {
  const o = {}; const rest = [];
  for (let i = 0; i < argv.length; i++) { if (argv[i].startsWith('--')) o[argv[i].slice(2)] = argv[++i]; else rest.push(argv[i]); }
  return [rest, o];
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const [rest, o] = args(process.argv.slice(2));
  const cmd = rest[0];
  try {
    if (cmd === 'set') {
      const doc = applyRating(load(), rest[1] ?? '', { stars: o.stars, evidence: o.evidence, what: o.what, saw: o.saw, tests: o.tests, date: o.date ?? new Date().toISOString().slice(0, 10) });
      save(doc); fs.writeFileSync(MD, renderMarkdown(doc)); console.log('recorded; table rewritten');
    } else if (cmd === 'report') { fs.writeFileSync(MD, renderMarkdown(load())); console.log('table rewritten'); }
    else if (cmd === 'list') { for (const f of load().features.filter((x) => !rest[1] || x.feature.toLowerCase().includes(rest[1].toLowerCase()))) console.log(`${star(f.stars).padStart(9)}  ${f.evidence.padEnd(5)} ${f.lastTested ?? ''}  ${f.feature}`); }
    else if (cmd === 'export') { fs.writeFileSync(rest[1], JSON.stringify(exportRows(load()))); console.log('exported ' + rest[1]); }
    else { console.log('commands: set, report, list, export (see the top of this file)'); process.exit(cmd ? 1 : 0); }
  } catch (e) { console.error('error: ' + e.message); process.exit(1); }
}
