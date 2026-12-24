// Which cut-offs may the on-device wake check use? Reads a NEXUS log of a normal day (setting `wakeLocalCheck`: shadow).
//
//   node scripts/summarize-wake-local.mjs <log file> [more logs...] [--real 3,7] [--room 4,5]
//
// Every possible call has a [WAKE-LOCAL] line with its scores; the lines after it say what NEXUS did:
//   used     it woke and words followed                    counted as a real call
//   retried  dropped, and a used call came within 8 s      counted as a real call that was missed
//   nothing  it woke and nothing was said                  unclear: a false wake, or a call that was given up
//   dropped  the speech check rejected it                  unclear: room talk, or a call that was missed
// A log cannot settle the unclear ones, so they are listed with a number. Say which were real calls (--real) and which were
// not (--room); without that they are left out of the table. The words that were said are never printed.
import fs from 'node:fs';
import { fileURLToPath } from 'node:url';

/** The cut-offs in src-tauri/src/local_wake_check.rs (a test compares them). */
export const NOW = { takeYes: 1.0, takeNo: 2.5, voiceYes: 0.1, voiceNo: 0.15 };
const FOLLOW_MS = 30_000;
const RETRY_MS = 8_000;
/** Fewer than this of either kind decide nothing. */
export const ENOUGH = 20;

const number = (s) => (s === undefined || s === 'none' ? null : Number(s));

/** Log text -> the candidates in order, each with its scores and `outcome`. */
export function collect(text) {
  const found = [];
  let open = null;
  let woke = null;
  for (const raw of text.split('\n')) {
    const line = raw.replace(/\x1b\[[0-9;]*m/g, '');
    const at = Date.parse(line.match(/^\s*(\d{4}-\d\d-\d\dT[\d:.]+Z)/)?.[1] ?? '');
    const m = line.match(/\[WAKE-LOCAL\] mode=(\w+) prob=(\S+) takes=(\d+) word=(\S+) voice=(\S+)(?: need=(\S+))? verdict=(\w+)/);
    if (m) {
      open = { at, prob: Number(m[2]), takes: Number(m[3]), word: number(m[4]), voice: number(m[5]), need: number(m[6]), verdict: m[7], outcome: 'unknown' };
      found.push(open);
    } else if (open && /verify: verified candidate/.test(line)) {
      open.outcome = 'nothing';
      woke = open;
      open = null;
    } else if (open && /verify: .*SUPPRESSED/.test(line)) {
      open.outcome = 'dropped';
      open = null;
    } else if (woke && /stt-capture: transcript = '(?!',)/.test(line)) {
      if (!(at - woke.at > FOLLOW_MS)) woke.outcome = 'used';
      woke = null;
    }
  }
  found.forEach((c, i) => {
    const next = found[i + 1];
    if (c.outcome === 'dropped' && next?.outcome === 'used' && next.at - c.at <= RETRY_MS) c.outcome = 'retried';
  });
  return found.map((c, i) => ({ ...c, id: i + 1 }));
}

/** true = a real call, false = not one, null = nobody knows. The owner's word wins. */
export function truth(c, real = [], room = []) {
  if (real.includes(c.id)) return true;
  if (room.includes(c.id)) return false;
  return c.outcome === 'used' || c.outcome === 'retried' ? true : null;
}

const scored = (c) => c.word !== null && c.voice !== null && c.need !== null;
// scores are logged with three decimals; without this 0.6 >= 0.5 + 0.1 is false
const EPS = 1e-6;
export const wakes = (c, k) => scored(c) && c.word <= k.takeYes + EPS && c.voice >= c.need + k.voiceYes - EPS;
export const drops = (c, k) => scored(c) && c.word >= k.takeNo - EPS && c.voice <= c.need - k.voiceNo + EPS;

/** For each pair of cut-offs: how many it would decide rightly and wrongly. */
export function table(known, side) {
  const rows = [];
  const [words, margins] = side === 'wake' ? [[0.8, 0.9, 1.0, 1.1, 1.2, 1.4], [0.05, 0.1, 0.15]] : [[2.0, 2.25, 2.5, 2.75, 3.0], [0.1, 0.15, 0.2]];
  for (const word of words) {
    for (const margin of margins) {
      const k = side === 'wake' ? { takeYes: word, voiceYes: margin } : { takeNo: word, voiceNo: margin };
      const hit = known.filter((c) => (side === 'wake' ? wakes : drops)(c, k));
      const right = hit.filter((c) => c.real === (side === 'wake')).length;
      rows.push({ word, margin, right, wrong: hit.length - right });
    }
  }
  return rows;
}

/** The strictest pair among those without a mistake that decide the most; null when none decides anything. */
export function best(rows, side) {
  const strict = side === 'wake' ? (r) => -r.word * 10 + r.margin : (r) => r.word * 10 + r.margin;
  return rows.filter((r) => r.wrong === 0 && r.right > 0).sort((a, b) => b.right - a.right || strict(b) - strict(a))[0] ?? null;
}

export function report(all, real = [], room = []) {
  const out = [];
  const known = all.map((c) => ({ ...c, real: truth(c, real, room) }));
  const count = (o) => all.filter((c) => c.outcome === o).length;
  out.push(`${all.length} possible calls: ${count('used')} used, ${count('retried')} retried, ${count('nothing')} woke for nothing, ${count('dropped')} dropped, ${count('unknown')} without an end in the log.`);
  const noWord = all.filter((c) => c.word === null).length;
  const noVoice = all.filter((c) => c.voice === null || c.need === null).length;
  if (noWord) out.push(`${noWord} have no word score: record the takes first (Command Hub, Voice Lock).`);
  if (noVoice) out.push(`${noVoice} have no voice score, or come from a version that did not log the needed one.`);

  const unclear = known.filter((c) => c.real === null);
  if (unclear.length) {
    out.push('', 'Unclear. Give the numbers of real calls to --real and of everything else to --room:');
    for (const c of unclear) {
      const when = Number.isNaN(c.at) ? '?' : new Date(c.at).toLocaleString();
      out.push(`  #${c.id}  ${when}  ${c.outcome}  word ${c.word ?? '-'}  voice ${c.voice ?? '-'} (needs ${c.need ?? '-'})`);
    }
  }

  const usable = known.filter((c) => c.real !== null && scored(c));
  const reals = usable.filter((c) => c.real).length;
  const rooms = usable.length - reals;
  out.push('', `Judged on ${reals} real calls and ${rooms} others that have both scores.`);
  if (!usable.length) return out.join('\n');
  for (const side of ['wake', 'drop']) {
    const rows = table(usable, side);
    const [good, bad, total] = side === 'wake' ? ['real calls woken at once', 'false wakes', reals] : ['others dropped at once', 'real calls lost', rooms];
    out.push('', side === 'wake' ? 'Wake at once (word at most, voice above the needed score by at least)' : 'Drop at once (word at least, voice below the needed score by at least)');
    out.push(`  word   voice   ${good}   ${bad}`);
    for (const r of rows) {
      const now = side === 'wake' ? r.word === NOW.takeYes && r.margin === NOW.voiceYes : r.word === NOW.takeNo && r.margin === NOW.voiceNo;
      out.push(`  ${r.word.toFixed(2)}   ${r.margin.toFixed(2)}    ${`${r.right}/${total}`.padEnd(good.length)}   ${r.wrong}${now ? '   <- now' : ''}`);
    }
    const b = best(rows, side);
    out.push(b ? `  Best without a mistake: word ${b.word.toFixed(2)}, voice ${b.margin.toFixed(2)}` : '  No pair decides anything without a mistake: leave this side off.');
  }
  if (reals < ENOUGH || rooms < ENOUGH) out.push('', `Too little to decide on: at least ${ENOUGH} of each kind are needed. Keep the setting at shadow.`);
  return out.join('\n');
}

export function args(argv) {
  const files = [];
  const lists = { '--real': [], '--room': [] };
  for (let i = 0; i < argv.length; i++) {
    if (argv[i] in lists) {
      const ids = (argv[++i] ?? '').split(',').map(Number);
      if (!ids.every((n) => Number.isInteger(n) && n > 0)) throw new Error(`${argv[i - 1]} needs numbers like 3,7`);
      lists[argv[i - 1]].push(...ids);
    } else files.push(argv[i]);
  }
  const both = lists['--real'].filter((n) => lists['--room'].includes(n));
  if (both.length) throw new Error(`#${both.join(', #')} cannot be both a real call and not one`);
  return { files, real: lists['--real'], room: lists['--room'] };
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  let a;
  try {
    a = args(process.argv.slice(2));
    if (!a.files.length) throw new Error('usage: node scripts/summarize-wake-local.mjs <log file>... [--real 3,7] [--room 4,5]');
  } catch (e) {
    console.error(e.message);
    process.exit(2);
  }
  // Windows PowerShell redirects write UTF-16; everything else here is UTF-8
  const text = a.files.map((f) => {
    const b = fs.readFileSync(f);
    return b[0] === 0xff && b[1] === 0xfe ? b.toString('utf16le') : b.toString('utf8');
  });
  const all = collect(text.join('\n'));
  if (!all.length) {
    console.log('No [WAKE-LOCAL] lines found. Is wakeLocalCheck set to off?');
    process.exit(1);
  }
  console.log(report(all, a.real, a.room));
}
