#!/usr/bin/env node
// Live wake-word hit-rate counter. Reads the personal NEXUS log from a start time and counts what the wake chain did.
//
//   node scripts/wake-live-count.mjs <start-ISO-UTC> <attempts>
//
// Protocol: note the start time, say "Hey Nexus" <attempts> times (normal voice, wait for the orb or ~5 s, cancel),
// then run this. Hit rate = confirmed wakes / attempts. Transcripts are printed so false wakes can be told apart.
import { readFileSync, existsSync } from 'node:fs';
import { join } from 'node:path';

const [since, attemptsArg] = process.argv.slice(2);
if (!since) { console.error('usage: node scripts/wake-live-count.mjs <start-ISO-UTC> [attempts]'); process.exit(2); }
const attempts = Number(attemptsArg) || 0;
const dir = join(process.env.APPDATA || '', 'com.nexus.assistant', 'logs');
const files = ['nexus.old.log', 'nexus.log'].map(f => join(dir, f)).filter(existsSync);
const strip = s => s.replace(/\x1b\[[0-9;]*m/g, '');
const lines = files.flatMap(f => readFileSync(f, 'utf8').split(/\r?\n/)).map(strip)
  .filter(l => /^\d{4}-\d\d-\d\dT/.test(l) && l.slice(0, 26) >= since).sort();

const rows = [];
let candidates = 0;
for (const l of lines) {
  const t = l.slice(11, 19);
  if (/stage-1 candidate \(prob|instant neural trigger/.test(l)) candidates++;
  let m;
  if ((m = /STT confirmed '([^']*)'/.exec(l))) rows.push([t, 'WAKE', m[1]]);
  else if ((m = /retry read '([^']*)' → firing/.exec(l))) rows.push([t, 'WAKE', m[1]]);
  else if (/decision=wake/.test(l)) rows.push([t, 'WAKE', '(smart check, no transcript)']);
  else if (/instant neural trigger/.test(l)) rows.push([t, 'WAKE', '(instant, no transcript)']);
  else if (/firing \(fail-open|stands alone, firing/.test(l)) rows.push([t, 'WAKE', '(speech check failed, woke anyway)']);
  else if ((m = /transcript '([^']*)' rejected/.exec(l))) rows.push([t, 'reject', m[1]]);
  else if (/SUPPRESSED/.test(l)) rows.push([t, 'reject', l.replace(/.*verify: /, '').slice(0, 70)]);
  else if (/REJECTED by speaker verification/.test(l)) rows.push([t, 'reject', 'speaker check said not you']);
}
for (const [t, what, text] of rows) console.log(`${t}  ${what.padEnd(6)}  ${text}`);
const wakes = rows.filter(r => r[1] === 'WAKE').length;
console.log(`\nstage-1 candidates: ${candidates}   confirmed wakes: ${wakes}   rejected: ${rows.length - wakes}`);
if (attempts) console.log(`attempts said: ${attempts}   HIT RATE: ${(100 * Math.min(wakes, attempts) / attempts).toFixed(1)}%   (stage 1 heard: ${(100 * Math.min(candidates, attempts) / attempts).toFixed(1)}%)`);
