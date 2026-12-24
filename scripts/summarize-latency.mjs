// Table from a NEXUS log: how long from the end of speech to the first sound or the action, per stage.
//
//   node scripts/summarize-latency.mjs <log file> [more logs...]
//
// Reads four kinds of line; none of them holds a word that was said:
//   [LAT] endwait .. | stt .. | hop .. | parse .. | answer .. | tts .. | total ..     every spoken reply
//   [LAT-ACT] <kind> <confirmed|unconfirmed> | endwait .. | .. | act .. | total ..    every action
//   [LAT-WAKE] <checked|direct> | total ..                                            every wake
//   [LAT-OUT] <early|after|stored> | output .. | stage .. | held ..                   every spoken line
// `held` is how long audio that was ready waited for the speaker and the caption (setting `speechAhead`: early or after).
// Only confirmed actions are timed; unconfirmed ones are counted. Replies with a cloud answer are kept apart from
// replies without one.
import fs from 'node:fs';
import { fileURLToPath } from 'node:url';

const STAGES = ['endwait', 'stt', 'hop', 'parse', 'answer', 'act', 'tts', 'total', 'output', 'stage', 'held'];

/** Smallest value that at least `q` of the sorted values do not exceed. */
export const pick = (v, q) => (v.length ? v[Math.min(v.length - 1, Math.ceil(q * v.length) - 1)] : undefined);

/** Log text -> Map of group name -> { rows, unconfirmed }. */
export function collect(text, groups = new Map()) {
  const group = (name) => {
    if (!groups.has(name)) groups.set(name, { unconfirmed: 0, rows: [] });
    return groups.get(name);
  };
  const stages = (rest) => Object.fromEntries([...rest.matchAll(/(\w+) (\d+)ms/g)].map((x) => [x[1], Number(x[2])]));
  for (const line of text.split('\n')) {
    let m;
    if ((m = line.match(/\[LAT-ACT\] (\w+) (confirmed|unconfirmed) \| (.*)/))) {
      const g = group(m[1]);
      if (m[2] === 'unconfirmed') g.unconfirmed++;
      else g.rows.push(stages(m[3]));
    } else if ((m = line.match(/\[LAT-WAKE\] (\w+) \| (.*)/))) {
      group(`wake (${m[1]})`).rows.push(stages(m[2]));
    } else if ((m = line.match(/\[LAT-OUT\] (\w+) \| (.*)/))) {
      group(`voice start (${m[1]})`).rows.push(stages(m[2]));
    } else if ((m = line.match(/\[LAT\] (.*)/))) {
      const row = stages(m[1]);
      if (row.total === undefined) continue;
      group(row.answer === undefined ? 'spoken reply' : /\| streamed\b/.test(m[1]) ? 'cloud answer (streamed)' : 'cloud answer').rows.push(row);
    }
  }
  return groups;
}

export function report(groups) {
  const out = [];
  for (const [name, g] of groups) {
    out.push('', `${name}: ${g.rows.length} timed${g.unconfirmed ? `, ${g.unconfirmed} unconfirmed (not timed)` : ''}`);
    if (!g.rows.length) continue;
    out.push('stage     median     p90     p95   (ms)');
    for (const stage of STAGES) {
      const v = g.rows.map((r) => r[stage]).filter((x) => x !== undefined).sort((a, b) => a - b);
      if (v.length) out.push(stage.padEnd(8) + [0.5, 0.9, 0.95].map((q) => String(pick(v, q)).padStart(8)).join(''));
    }
    if (g.rows.length < 20) out.push('(fewer than 20: p90 and p95 are only the slowest ones)');
  }
  return out.join('\n');
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const files = process.argv.slice(2);
  if (!files.length) {
    console.error('usage: node scripts/summarize-latency.mjs <log file>...');
    process.exit(2);
  }
  const groups = new Map();
  for (const file of files) {
    // Windows PowerShell redirects write UTF-16; everything else here is UTF-8
    const bytes = fs.readFileSync(file);
    collect(bytes[0] === 0xff && bytes[1] === 0xfe ? bytes.toString('utf16le') : bytes.toString('utf8'), groups);
  }
  if (!groups.size) {
    console.log('No [LAT], [LAT-ACT], [LAT-WAKE] or [LAT-OUT] lines found.');
    process.exit(1);
  }
  console.log(report(groups));
}
