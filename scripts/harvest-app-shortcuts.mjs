#!/usr/bin/env node
// Harvest app shortcuts from permissive open-source data into app-pack CANDIDATES (plan 251, phase A2).
//
// Run by hand, never at build time, so a network change can never change a build.
//
//   node scripts/harvest-app-shortcuts.mjs            fetch the pinned sources, write the candidate files + report
//   node scripts/harvest-app-shortcuts.mjs --check    rebuild from the pinned sources and fail if the files differ
//   node scripts/harvest-app-shortcuts.mjs --refresh-lock   move the pins to each repo's current commit (review the diff!)
//   node scripts/harvest-app-shortcuts.mjs promote <app> --checked "<what you checked, when>"
//                                                     move one checked app into the packs NEXUS actually loads
//
// Candidates (src-tauri/src/shortcuts/candidates/*.json) are NOT loaded by NEXUS. They are validated by the same
// loader as the shipped packs (packs.rs test), so promoting one can never break the build. Promotion needs a
// `--checked` note because harvested chords are not trusted until someone pressed them in the real app.
//
// Sources and licences (see scripts/harvest-sources.lock.json):
//   * talonhub/community (MIT): Windows key bindings (`actions.key("...")`) of app contexts that apply on Windows.
//   * pawamoy/keycut-data (MPL-2.0): Gmail and GitHub web shortcuts. MPL is file-level copyleft, so these packs
//     live in their own files (`*_mpl.json`) and keep the licence field.
// Never add GPL (Fechin/reference) or non-commercial data: packs.rs refuses those licences.
//
// Downloaded files are data: they are only read as text and parsed, never run.

import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const LOCK = join(ROOT, 'scripts', 'harvest-sources.lock.json');
const CACHE = join(ROOT, '.harvest-cache');
const SHORTCUTS = join(ROOT, 'src-tauri', 'src', 'shortcuts');
const CANDIDATES = join(SHORTCUTS, 'candidates');
const OUT_MIT = join(CANDIDATES, 'harvested_packs.json');
const OUT_MPL = join(CANDIDATES, 'harvested_packs_mpl.json');
const SEED_MIT = join(SHORTCUTS, 'seed_packs.json');
const SEED_MPL = join(SHORTCUTS, 'seed_packs_mpl.json');
const SEED_WINDOWS = join(SHORTCUTS, 'seed_windows.json');
const REPORT = join(ROOT, 'docs', 'testing', 'app-knowledge', 'harvest-report.md');

// ---------------------------------------------------------------------------------------------------------------
// Chords

const TALON_KEYS = {
  pageup: 'PageUp', pagedown: 'PageDown', pgup: 'PageUp', pgdown: 'PageDown',
  up: 'Up', down: 'Down', left: 'Left', right: 'Right', home: 'Home', end: 'End',
  esc: 'Esc', escape: 'Esc', enter: 'Enter', return: 'Enter', tab: 'Tab', space: 'Space',
  backspace: 'Backspace', delete: 'Delete', del: 'Delete', insert: 'Insert',
  slash: '/', comma: ',', period: '.', dot: '.', semicolon: ';', equal: '=', minus: '-', dash: '-',
  grave: '`', backtick: '`', apostrophe: "'", quote: "'", backslash: '\\',
  lbracket: '[', rbracket: ']', '[': '[', ']': ']', plus: 'Plus',
};
const MODS = { ctrl: 'Ctrl', control: 'Ctrl', shift: 'Shift', alt: 'Alt', super: 'Win', win: 'Win' };
const MOD_ORDER = ['Ctrl', 'Alt', 'Shift', 'Win'];
const PUNCT = new Set(['=', '-', ',', '.', '/', ';', '`', '[', '\\', ']', "'"]);

/** One main key in our chord syntax, or null when keys.rs cannot send it. */
export function mainKey(tok) {
  const t = tok.trim();
  if (t.length === 1) {
    if (/[a-z0-9]/i.test(t)) return t.toUpperCase();
    if (PUNCT.has(t)) return t;
    if (t === '+') return 'Plus';
    return null; // shifted symbols (?, #, !) are not one key
  }
  const lower = t.toLowerCase();
  if (/^f([1-9]|1[0-9]|2[0-4])$/.test(lower)) return lower.toUpperCase();
  return TALON_KEYS[lower] ?? null;
}

function joinChord(mods, key) {
  const seen = new Set(mods);
  if (seen.size !== mods.length) return null;
  return [...MOD_ORDER.filter((m) => seen.has(m)), key].join('+');
}

/** Modifiers + main key to a chord. A literal "+" is Shift plus the "=" key on a US layout, so Shift is added
 *  when the source did not say it (Gmail's "+" = mark important; without Shift it would type "="). */
function finishChord(mods, keyTok) {
  const key = mainKey(keyTok);
  if (!key) return { error: `key '${keyTok}' cannot be sent as one key` };
  const all = keyTok.trim() === '+' && !mods.includes('Shift') ? [...mods, 'Shift'] : mods;
  const chord = joinChord(all, key);
  return chord ? { chord } : { error: 'duplicate modifier' };
}

/** Talon key text ("ctrl-shift-tab") to our chord ("Ctrl+Shift+Tab"). Sequences ("ctrl-k ctrl-w") and
 *  macOS cmd chords are refused with a reason. */
export function talonKeyToChord(text) {
  const s = text.trim().toLowerCase();
  if (!s) return { error: 'empty key' };
  if (/\s/.test(s)) return { error: 'key sequence (several presses)' };
  if (/(^|-)cmd(-|$)/.test(s)) return { error: 'macOS cmd key' };
  // A "-" main key is written "-" alone or "ctrl--".
  const parts = s === '-' ? ['-'] : s.endsWith('--') ? [...s.slice(0, -2).split('-'), '-'] : s.split('-');
  const keyTok = parts.pop();
  const mods = [];
  for (const p of parts) {
    const m = MODS[p];
    if (!m) return { error: `unknown modifier '${p}'` };
    mods.push(m);
  }
  return finishChord(mods, keyTok);
}

/** keycut key text ("Ctrl-Shift-+", "Ctrl--", "s", "gn") to our chord. */
export function keycutKeyToChord(text) {
  const s = String(text).trim();
  if (!s) return { error: 'empty key' };
  if (s.includes('⌘')) return { error: 'macOS key' };
  let parts;
  if (s.endsWith('--')) parts = [...s.slice(0, -2).split('-'), '-'];
  else if (s === '-') parts = ['-'];
  else parts = s.split('-');
  const keyTok = parts.pop();
  if (keyTok.length > 1 && /^[a-z]+$/.test(keyTok) && !mainKey(keyTok)) {
    return { error: 'key sequence (several presses)' };
  }
  const mods = [];
  for (const p of parts) {
    const m = MODS[p.toLowerCase()];
    if (!m) return { error: `unknown modifier '${p}'` };
    mods.push(m);
  }
  return finishChord(mods, keyTok);
}

/** Enter, Delete and Alt+F4 send, delete or close: packs.rs refuses them as `safe`. */
export function isRiskyChord(chord) {
  const parts = chord.split('+');
  const key = parts.at(-1);
  return key === 'Enter' || key === 'Delete' || (key === 'F4' && parts.includes('Alt'));
}

// Word stems, so "removes", "archiving" and "deleted" count too. "block of text" is formatting, not blocking.
const CONFIRM_WORDS = /\b(send|delet|trash|remov|archiv|spam|report|block(?! of)|discard|leav|declin|answer|call|hang|post|submit|forward|unsubscrib|clos|quit|exit|merg|approv|deafen|mute)\w*/;

/** Conservative default safety. A person can relax it when promoting. */
export function safetyFor(id, label, chord) {
  if (isRiskyChord(chord)) return 'confirm';
  // "go forward" is navigation, not forwarding a message.
  const words = `${id.replace(/_/g, ' ')} ${label}`.toLowerCase().replace(/\bgo forward\b/g, 'go ahead');
  return CONFIRM_WORDS.test(words) ? 'confirm' : 'safe';
}

// ---------------------------------------------------------------------------------------------------------------
// Talon

/** `notepad\+\+\.exe` (regex text) -> `notepad++.exe` */
const unescapeRegex = (s) => s.replace(/\\(.)/g, '$1').toLowerCase();

/** Windows executables and browser hosts a Talon app definition names. */
export function parseTalonApps(source) {
  const exes = new Set();
  const domains = new Set();
  // Every string assigned to `apps.X` / `mod.apps.X`.
  const re = /(?:mod\.)?apps\.([a-z0-9_]+)\s*=\s*r?("""[\s\S]*?"""|"[^"\n]*")/g;
  let m;
  const names = new Set();
  while ((m = re.exec(source))) {
    names.add(m[1]);
    const body = m[2].replace(/^"""|"""$|^"|"$/g, '');
    // A definition can hold several alternatives separated by lines that start a new `os:`/`tag:`/`app.` rule.
    for (const exe of body.matchAll(/app\.exe:\s*\/\^?([a-z0-9_.\\+-]+?)\$?\/i?/gi)) {
      exes.add(unescapeRegex(exe[1]));
    }
    for (const nm of body.matchAll(/app\.name:\s*([A-Za-z0-9_.+-]+\.exe)\b/gi)) {
      exes.add(nm[1].toLowerCase());
    }
    for (const host of body.matchAll(/browser\.host:\s*([a-z0-9.-]+)/gi)) domains.add(host[1].toLowerCase());
    // A definition limited to mac or linux names nothing for Windows.
    if (/os:\s*(mac|linux)/.test(body) && !/os:\s*windows/.test(body)) {
      for (const exe of body.matchAll(/app\.exe:\s*\/\^?([a-z0-9_.\\+-]+?)\$?\/i?/gi)) {
        exes.delete(unescapeRegex(exe[1]));
      }
    }
  }
  return { names: [...names], exes: [...exes].sort(), domains: [...domains].sort() };
}

/** Does a context-matches block apply on Windows? (no `os:` line, or `os: windows` among them) */
export function appliesOnWindows(matches) {
  const oses = [...matches.matchAll(/os:\s*([a-z]+)/g)].map((x) => x[1]);
  return oses.length === 0 || oses.includes('windows');
}

/** `def name(): actions.key("...")` bodies of a Talon file, when the file's context applies on Windows.
 *  Returns { actions: [{name, key}], skipped: [{name, reason}] }. */
export function parseTalonActions(source, fileName = '') {
  const out = { actions: [], skipped: [] };
  if (/_(mac|linux)\.py$/.test(fileName)) return out;
  // Each Context variable has its own `matches`; a file can mix a Windows context with a mac-only one.
  const contexts = new Map();
  for (const m of source.matchAll(/^(\w+)\.matches\s*=\s*r?("""[\s\S]*?"""|"[^"\n]*")/gm)) {
    contexts.set(m[1], m[2]);
  }
  const lines = source.split(/\r?\n/);
  let owner = null; // the variable in the nearest `@<var>.action_class` decorator
  for (let i = 0; i < lines.length; i++) {
    const deco = lines[i].match(/^@(\w+)\.action_class\b/);
    if (deco) {
      owner = deco[1];
      continue;
    }
    if (/^\S/.test(lines[i]) && !/^class\s/.test(lines[i]) && !lines[i].startsWith('@')) owner = null;
    const def = lines[i].match(/^(\s*)def\s+([a-z0-9_]+)\s*\(([^)]*)\)\s*(->[^:]*)?:\s*$/i);
    if (!def) continue;
    // Module defaults (`@mod.action_class`) apply everywhere; a Context applies where its matches say.
    if (owner && contexts.has(owner) && !appliesOnWindows(contexts.get(owner))) continue;
    if (!owner) continue; // a module-level helper or a method of a class that is not an action class
    const [, indent, name, params] = def;
    const body = [];
    for (let j = i + 1; j < lines.length; j++) {
      const l = lines[j];
      if (l.trim() === '') continue;
      const ind = l.match(/^\s*/)[0];
      if (ind.length <= indent.length) break;
      body.push(l.trim());
    }
    const stmts = body.filter((l) => !/^""".*"""$/.test(l) && !l.startsWith('#'));
    const keyCall = stmts.length === 1 ? stmts[0].match(/^actions\.key\(\s*"([^"]+)"\s*\)$/) : null;
    if (!keyCall) {
      if (stmts.some((s) => s.startsWith('actions.key('))) out.skipped.push({ name, reason: 'does more than one key press' });
      continue;
    }
    if (params.trim()) {
      out.skipped.push({ name, reason: 'takes an argument' });
      continue;
    }
    out.actions.push({ name, key: keyCall[1].replace(/\\(.)/g, '$1') }); // Python string escapes ("\\" is one backslash)
  }
  return out;
}

/** "messaging_unread_next" -> { id: "unread_next", label: "next unread" } */
export function talonIdAndLabel(name, app) {
  let id = name;
  for (const p of [`${app}_`, 'messaging_']) if (id.startsWith(p)) id = id.slice(p.length);
  const words = id.split('_');
  const last = words.at(-1);
  if (['next', 'previous', 'last'].includes(last) && words.length > 1) words.unshift(words.pop());
  return { id, label: words.join(' ') };
}

// ---------------------------------------------------------------------------------------------------------------
// keycut (YAML subset: `Category:` then `- action: text` / `keys: [a, b]`, with `>` folded actions)

export function parseKeycut(yaml) {
  const out = [];
  const lines = yaml.split(/\r?\n/);
  let action = null;
  let folding = false;
  for (const raw of lines) {
    const line = raw.replace(/\s+$/, '');
    if (!line) continue;
    const a = line.match(/^- action:\s*(.*)$/);
    if (a) {
      folding = a[1] === '>' || a[1] === '>-';
      action = folding ? '' : a[1].replace(/^['"]|['"]$/g, '');
      continue;
    }
    const k = line.match(/^\s+keys:\s*\[(.*)\]\s*$/);
    if (k && action !== null) {
      const keys = splitYamlList(k[1]);
      out.push({ action: action.trim(), win: keys[0] ?? '' });
      action = null;
      folding = false;
      continue;
    }
    if (folding && /^\s+/.test(line)) action += ` ${line.trim()}`;
  }
  return out;
}

function splitYamlList(s) {
  const items = [];
  let cur = '';
  let q = null;
  for (const c of s) {
    if (q) {
      if (c === q) q = null;
      else cur += c;
    } else if (c === "'" || c === '"') q = c;
    else if (c === ',') {
      items.push(cur.trim());
      cur = '';
    } else cur += c;
  }
  if (cur.trim()) items.push(cur.trim());
  return items;
}

/** "Go to Notifications." -> { id: "go_to_notifications", label: "go to notifications" } (first clause, short) */
export function textIdAndLabel(text) {
  const first = text.split(/[.;:(]/)[0].trim().toLowerCase();
  const words = first.split(/\s+/).filter(Boolean).slice(0, 6);
  // Drop dangling small words left by the cut ("bold all or some of your" -> "bold all or some").
  while (words.length > 1 && /^(of|your|the|a|an|in|to|as|and|or|on|for|with)$/.test(words.at(-1))) words.pop();
  const label = words.join(' ');
  const id = words.join('_').replace(/[^a-z0-9_]/g, '').replace(/_+/g, '_').replace(/^_|_$/g, '');
  return { id, label };
}

// ---------------------------------------------------------------------------------------------------------------
// Building packs

/** Turn harvested entries into one pack's actions. Chords used twice are dropped (with a reason) because the
 *  loader refuses a pack that binds one chord to two actions, and guessing which is right is not honest. */
export function buildActions(entries, report) {
  const byChord = new Map();
  for (const e of entries) {
    const list = byChord.get(e.chord) ?? [];
    list.push(e);
    byChord.set(e.chord, list);
  }
  const actions = {};
  for (const [chord, list] of byChord) {
    const ids = [...new Set(list.map((e) => e.id))];
    if (ids.length > 1) {
      for (const e of list) report.push({ ...e, reason: `${chord} is also bound to ${ids.filter((i) => i !== e.id).join(', ')}` });
      continue;
    }
    const e = list[0];
    if (actions[e.id]) {
      report.push({ ...e, reason: `id ${e.id} already used for ${actions[e.id].chord}` });
      continue;
    }
    actions[e.id] = { chord, label: e.label, safety: safetyFor(e.id, e.label, chord) };
  }
  return Object.fromEntries(Object.entries(actions).sort(([a], [b]) => a.localeCompare(b)));
}

/** Executables NEXUS must never target with packs: browsers and terminals (seed families) and password managers. */
export function blockedExes(seedWindows) {
  const blocked = new Set(['1password.exe', 'bitwarden.exe', 'keepass.exe', 'keepassxc.exe', 'lastpass.exe']);
  for (const [name, fam] of Object.entries(seedWindows.families ?? {})) {
    if (name === 'browser' || fam.no_global) for (const e of fam.exes ?? []) blocked.add(e.toLowerCase());
  }
  return blocked;
}

export function harvestTalon(lock, read, seedWindows) {
  const blocked = blockedExes(seedWindows);
  const packs = [];
  const dropped = [];
  for (const app of lock.apps) {
    const files = app.files.map((f) => ({ path: f, text: read(lock, f) }));
    const exes = new Set();
    const domains = new Set();
    for (const f of files) {
      const d = parseTalonApps(f.text);
      d.exes.forEach((e) => exes.add(e));
      d.domains.forEach((h) => domains.add(h));
    }
    (app.extra_exes ?? []).forEach((e) => exes.add(e.toLowerCase()));
    for (const e of [...exes]) {
      if (blocked.has(e)) {
        exes.delete(e);
        dropped.push({ app: app.app, id: '-', chord: '-', reason: `${e} is a browser, terminal or password manager` });
      }
    }
    if (exes.size === 0 && domains.size === 0) {
      dropped.push({ app: app.app, id: '-', chord: '-', reason: 'Talon names no Windows exe or web host for this app' });
      continue;
    }
    // Windows-specific files win over generic ones for the same action.
    const ordered = [...files].sort((a, b) => Number(/_win(_linux)?\.py$/.test(a.path)) - Number(/_win(_linux)?\.py$/.test(b.path)));
    const byName = new Map();
    for (const f of ordered) {
      const { actions, skipped } = parseTalonActions(f.text, f.path);
      for (const s of skipped) dropped.push({ app: app.app, id: s.name, chord: '-', reason: s.reason });
      for (const a of actions) byName.set(a.name, { ...a, file: f.path });
    }
    const entries = [];
    for (const a of byName.values()) {
      const { id, label } = talonIdAndLabel(a.name, app.talon_name ?? app.app);
      const c = talonKeyToChord(a.key);
      if (c.error) {
        dropped.push({ app: app.app, id, chord: a.key, reason: c.error });
        continue;
      }
      entries.push({ app: app.app, id, label, chord: c.chord });
    }
    const report = [];
    const actions = buildActions(entries, report);
    dropped.push(...report);
    if (Object.keys(actions).length === 0) {
      dropped.push({ app: app.app, id: '-', chord: '-', reason: 'no single-key Windows actions left' });
      continue;
    }
    const pack = {
      app: app.app,
      display: app.display,
      source: `talonhub/community@${lock.sha.slice(0, 12)} ${app.files.join(', ')}`,
      licence: lock.licence,
      checked: 'not checked live (harvested candidate)',
      actions,
    };
    if (exes.size) pack.exes = [...exes].sort();
    if (domains.size) pack.domains = [...domains].sort();
    packs.push(pack);
  }
  return { packs, dropped };
}

export function harvestKeycut(lock, read) {
  const packs = [];
  const dropped = [];
  for (const app of lock.apps) {
    const rows = parseKeycut(read(lock, app.file));
    const entries = [];
    for (const r of rows) {
      const { id, label } = textIdAndLabel(r.action);
      if (!id) continue;
      const c = keycutKeyToChord(r.win);
      if (c.error) {
        dropped.push({ app: app.app, id, chord: r.win, reason: c.error });
        continue;
      }
      entries.push({ app: app.app, id, label, chord: c.chord });
    }
    const report = [];
    const actions = buildActions(entries, report);
    dropped.push(...report);
    packs.push({
      app: app.app,
      display: app.display,
      domains: app.domains,
      source: `pawamoy/keycut-data@${lock.sha.slice(0, 12)} ${app.file}`,
      licence: lock.licence,
      checked: 'not checked live (harvested candidate)',
      note: app.note,
      actions,
    });
  }
  return { packs, dropped };
}

export function renderPacks(packs, comment) {
  return `${JSON.stringify({ version: 1, _comment: comment, packs }, null, 2)}\n`;
}

export function renderReport(sources, talon, keycut) {
  const count = (packs) => packs.reduce((n, p) => n + Object.keys(p.actions).length, 0);
  const lines = [
    '# Harvest report (plan 251, A2)',
    '',
    'Written by `node scripts/harvest-app-shortcuts.mjs`. Do not edit by hand.',
    '',
    'These packs are **candidates**: NEXUS does not load them. A pack is promoted only after its chords were pressed in the real app (`promote <app> --checked "..."`).',
    '',
    '## Sources',
    '',
    ...sources.map((s) => `- \`${s.repo}\` at \`${s.sha}\` (${s.licence})`),
    '',
    '## Candidate packs',
    '',
    '| App | Matches | Actions | Confirm-tier |',
    '|---|---|---|---|',
    ...[...talon.packs, ...keycut.packs].map((p) => {
      const n = Object.keys(p.actions).length;
      const c = Object.values(p.actions).filter((a) => a.safety !== 'safe').length;
      const where = [...(p.exes ?? []), ...(p.domains ?? [])].join(', ');
      return `| ${p.display} (\`${p.app}\`) | ${where} | ${n} | ${c} |`;
    }),
    '',
    `Total: ${talon.packs.length + keycut.packs.length} packs, ${count(talon.packs) + count(keycut.packs)} actions.`,
    '',
    '## Dropped',
    '',
    '| App | Action | Key | Why |',
    '|---|---|---|---|',
    ...[...talon.dropped, ...keycut.dropped].map((d) => `| ${d.app} | ${d.id} | \`${String(d.chord).replace(/\|/g, '\\|')}\` | ${d.reason} |`),
    '',
  ];
  return lines.join('\n');
}

// ---------------------------------------------------------------------------------------------------------------
// Fetching (pinned commit + SHA-256 per file)

const sha256 = (s) => createHash('sha256').update(s).digest('hex');

async function fetchText(repo, sha, path) {
  const url = `https://raw.githubusercontent.com/${repo}/${sha}/${path}`;
  const res = await fetch(url, { headers: { 'User-Agent': 'nexus-harvest' } });
  if (!res.ok) throw new Error(`${url}: HTTP ${res.status}`);
  return res.text();
}

function cachePath(repo, sha, path) {
  return join(CACHE, repo.replace('/', '__'), sha, path);
}

function filesOf(source) {
  return source.apps.flatMap((a) => a.files ?? [a.file]);
}

async function ensureCached(lock) {
  for (const src of [lock.talon, lock.keycut]) {
    src.hashes ??= {};
    for (const path of filesOf(src)) {
      const p = cachePath(src.repo, src.sha, path);
      if (!existsSync(p)) {
        const text = await fetchText(src.repo, src.sha, path);
        mkdirSync(dirname(p), { recursive: true });
        writeFileSync(p, text);
      }
      const h = sha256(readFileSync(p, 'utf8'));
      if (src.hashes[path] && src.hashes[path] !== h) {
        throw new Error(`${src.repo} ${path}: SHA-256 ${h} does not match the pinned ${src.hashes[path]}`);
      }
      src.hashes[path] = h;
    }
  }
}

const readCached = (src, path) => readFileSync(cachePath(src.repo, src.sha, path), 'utf8');

async function latestSha(repo) {
  const res = await fetch(`https://api.github.com/repos/${repo}/commits/HEAD`, { headers: { 'User-Agent': 'nexus-harvest', Accept: 'application/vnd.github+json' } });
  if (!res.ok) throw new Error(`${repo}: HTTP ${res.status}`);
  return (await res.json()).sha;
}

function build(lock) {
  const seedWindows = JSON.parse(readFileSync(SEED_WINDOWS, 'utf8'));
  const talon = harvestTalon(lock.talon, readCached, seedWindows);
  const keycut = harvestKeycut(lock.keycut, (src, f) => readCached(src, f));
  return {
    mit: renderPacks(talon.packs, 'CANDIDATES harvested from talonhub/community (MIT). NOT loaded by NEXUS. Promote one app with `node scripts/harvest-app-shortcuts.mjs promote <app> --checked "..."` after pressing its chords in the real app.'),
    mpl: renderPacks(keycut.packs, 'CANDIDATES harvested from pawamoy/keycut-data, licensed MPL-2.0 (https://mozilla.org/MPL/2.0/). Kept in its own file. NOT loaded by NEXUS until promoted.'),
    report: renderReport([lock.talon, lock.keycut], talon, keycut),
  };
}

// ---------------------------------------------------------------------------------------------------------------
// Promotion

export function promote(candidateDoc, seedDoc, app, checked) {
  if (!checked || !checked.trim()) throw new Error('promote needs --checked "<what you pressed and where, with the date>"');
  const pack = candidateDoc.packs.find((p) => p.app === app);
  if (!pack) throw new Error(`no candidate pack '${app}'`);
  const packs = seedDoc.packs.filter((p) => p.app !== app);
  packs.push({ ...pack, checked: checked.trim() });
  packs.sort((a, b) => a.app.localeCompare(b.app));
  return { ...seedDoc, packs };
}

// ---------------------------------------------------------------------------------------------------------------

async function main(argv) {
  const lock = JSON.parse(readFileSync(LOCK, 'utf8'));
  if (argv[0] === 'promote') {
    const app = argv[1];
    const i = argv.indexOf('--checked');
    const checked = i >= 0 ? argv[i + 1] : '';
    const mitDoc = JSON.parse(readFileSync(OUT_MIT, 'utf8'));
    const inMit = mitDoc.packs.some((p) => p.app === app);
    const [cand, seed] = inMit ? [OUT_MIT, SEED_MIT] : [OUT_MPL, SEED_MPL];
    const next = promote(JSON.parse(readFileSync(cand, 'utf8')), JSON.parse(readFileSync(seed, 'utf8')), app, checked);
    writeFileSync(seed, `${JSON.stringify(next, null, 2)}\n`);
    console.log(`promoted '${app}' into ${seed.replace(ROOT, '.')}. Review the safety levels, then run the Rust shortcuts tests.`);
    return 0;
  }
  if (argv.includes('--refresh-lock')) {
    for (const src of [lock.talon, lock.keycut]) {
      src.sha = await latestSha(src.repo);
      src.hashes = {};
    }
    await ensureCached(lock);
    writeFileSync(LOCK, `${JSON.stringify(lock, null, 2)}\n`);
    console.log('lock moved to the current commits; now run the harvest and review the diff');
    return 0;
  }
  await ensureCached(lock);
  const out = build(lock);
  if (argv.includes('--check')) {
    const same = [[OUT_MIT, out.mit], [OUT_MPL, out.mpl], [REPORT, out.report]].filter(([p, s]) => !existsSync(p) || readFileSync(p, 'utf8') !== s);
    if (same.length) {
      console.error(`harvest drift: ${same.map(([p]) => p.replace(ROOT, '.')).join(', ')} differ from the pinned sources`);
      return 1;
    }
    console.log('harvest OK (candidates match the pinned sources)');
    return 0;
  }
  mkdirSync(CANDIDATES, { recursive: true });
  writeFileSync(OUT_MIT, out.mit);
  writeFileSync(OUT_MPL, out.mpl);
  writeFileSync(REPORT, out.report);
  writeFileSync(LOCK, `${JSON.stringify(lock, null, 2)}\n`);
  console.log(`wrote ${OUT_MIT.replace(ROOT, '.')}, ${OUT_MPL.replace(ROOT, '.')} and ${REPORT.replace(ROOT, '.')}`);
  return 0;
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main(process.argv.slice(2)).then((code) => process.exit(code), (e) => {
    console.error(`harvest failed: ${e.message}`);
    process.exit(1);
  });
}
