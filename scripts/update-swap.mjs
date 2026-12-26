// Restart-to-update for a running NEXUS (plan docs/research/agent-hooks/01, P2).
//
// Windows cannot overwrite a running program, so `nexus build` used to fail at its very last step while NEXUS ran,
// and the owner had to quit it by hand. Windows does allow RENAMING a running program: before the compile, the
// running `nexus.exe` is moved aside to `nexus.exe.old-<time>` (NEXUS keeps running from it). After a successful
// build, the running copy is asked to quit through its own local port (token-protected, the agent-event token from
// its hook script), it finishes its current turn and exits, and its login task starts the new program. Nothing is
// ever killed: if the request is refused or unanswered, the old copy keeps running and the user is told.
import { copyFileSync, existsSync, readFileSync, readdirSync, renameSync, rmSync, openSync, closeSync } from 'node:fs';
import { join, basename, dirname } from 'node:path';
import { spawnSync } from 'node:child_process';

/** The token and port inside NEXUS's agent hook script (`Authorization: Bearer <token>`, `127.0.0.1:<port>`). Pure. */
export function parseHookScript(text) {
  const token = /Bearer ([A-Za-z0-9_\-.]{16,})/.exec(text || '')?.[1] || null;
  const port = Number(/127\.0\.0\.1:(\d{2,5})\//.exec(text || '')?.[1] || 0) || null;
  return token && port ? { token, port } : null;
}

/** The name the running program is moved to. Pure. */
export function asideName(exe, now = Date.now()) {
  return `${exe}.old-${now}`;
}

/** Old moved-aside programs next to `exe` (not the program itself). Pure over the names. */
export function leftovers(exe, names) {
  const base = basename(exe);
  return names.filter(n => n.startsWith(`${base}.old-`));
}

/** Data folder of a build profile on Windows. Pure. */
export function dataDir(env, profile) {
  return env.APPDATA ? join(env.APPDATA, profile === 'personal' ? 'com.nexus.assistant' : 'com.nexus.assistant.contributor') : null;
}

/** The newest moved-aside copy among `names` (by the time in its name), or null. Pure over the names. */
export function newestLeftover(exe, names) {
  const stamp = n => Number(n.slice(`${basename(exe)}.old-`.length)) || 0;
  return leftovers(exe, names).sort((a, b) => stamp(b) - stamp(a))[0] || null;
}

/** Can the linker write this file? Windows refuses while a program started from it runs. */
function writable(file) {
  try { closeSync(openSync(file, 'r+')); return true; } catch { return false; }
}

/**
 * cargo links into `deps/` and gives the result a second name beside it. After a build that was cut off, the running program
 * can be the file in `deps/`, and the next build then failed at its last step (LNK1104, 2026-12-26). A running file can be
 * renamed, so it makes room. Returns the new name, or null when nothing was in the way.
 */
export function freeLinkerOutput(exe, log = () => {}, now = Date.now(), canWrite = writable) {
  const inner = join(dirname(exe), 'deps', basename(exe));
  if (!existsSync(inner)) return null;
  for (const n of leftovers(inner, readdirSync(dirname(inner)))) {
    try { rmSync(join(dirname(inner), n)); } catch { /* still running: left for the next build */ }
  }
  if (canWrite(inner)) return null;
  const aside = asideName(inner, now);
  try {
    renameSync(inner, aside);
    return aside;
  } catch (e) {
    log(`Could not make room for the new program (${e.code || e.message}); the build may fail at its last step.`);
    return null;
  }
}

/**
 * Before the compile: move the current program aside and put a plain COPY back under its own name, so the login task
 * always finds a program even when this build is cut off (laptop shut down, session stopped) before `putBack` runs.
 * The copy is not the running file, so cargo can still replace it. Owner incident 2026-12-14: an interrupted build left
 * no `nexus.exe`, the next build then deleted the only moved-aside copy, and NEXUS did not start at login.
 * A missing program is first restored from the newest leftover; leftovers are deleted only while the program exists.
 * Returns the moved-aside name, or null when there was nothing to move.
 */
export function moveAside(exe, log = () => {}, now = Date.now()) {
  const dir = dirname(exe);
  const names = () => (existsSync(dir) ? readdirSync(dir) : []);
  if (!existsSync(exe)) {
    const newest = newestLeftover(exe, names());
    if (newest) {
      try {
        copyFileSync(join(dir, newest), exe);
        log(`The program was missing (an earlier build was cut off); restored it from ${newest}.`);
      } catch (e) {
        log(`The program is missing and ${newest} could not be restored (${e.code || e.message}).`);
      }
    }
  }
  if (existsSync(exe)) {
    for (const n of leftovers(exe, names())) {
      try { rmSync(join(dir, n)); } catch { /* still running: left for the next build */ }
    }
  }
  freeLinkerOutput(exe, log, now);
  if (!existsSync(exe)) return null;
  const aside = asideName(exe, now);
  try {
    renameSync(exe, aside);
    try {
      copyFileSync(aside, exe);
    } catch (e) {
      log(`Could not put a copy of the program back (${e.code || e.message}); it is restored if the build fails.`);
    }
    log(`Moved the current program aside (${basename(aside)}); a running NEXUS keeps working until it is swapped.`);
    return aside;
  } catch (e) {
    log(`Could not move the current program aside (${e.code || e.message}); the build may fail at its last step if NEXUS is running.`);
    return null;
  }
}

/** The login task's program path (`schtasks /query /tn NEXUS /v /fo LIST`), or null. Pure over the text. */
export function taskProgram(listText) {
  const line = (listText || '').split(/\r?\n/).find(l => /^Task To Run:/i.test(l));
  if (!line) return null;
  const cmd = line.replace(/^Task To Run:\s*/i, '').trim();
  const m = /^"([^"]+)"/.exec(cmd) || /^(\S+\.exe)/i.exec(cmd);
  return m ? m[1] : null;
}

/**
 * After a successful build: ask the running copy of this profile to quit, wait for it to close, start the new
 * program through the login task when that task runs this very program. `fetchImpl` and `run` are injectable.
 */
export async function swapRunning({ exe, env, profile, log = () => {}, fetchImpl = fetch, run = spawnSync, waitMs = 30000, sleep = ms => new Promise(r => setTimeout(r, ms)) }) {
  const dir = dataDir(env, profile);
  const script = dir && join(dir, 'agent_hooks', 'nexus-agent-event.cmd');
  const hook = script && existsSync(script) ? parseHookScript(readFileSync(script, 'utf8')) : null;
  if (!hook) return { asked: false, reason: 'no running-copy address known' };
  const url = `http://127.0.0.1:${hook.port}/app/quit-for-update`;
  let res;
  try {
    res = await fetchImpl(url, { method: 'POST', headers: { Authorization: `Bearer ${hook.token}` }, signal: AbortSignal.timeout(3000) });
  } catch {
    log('NEXUS is not running, so there is nothing to swap. Start it when you are ready.');
    return { asked: false, reason: 'not running' };
  }
  if (res.status !== 202) {
    log(`The running NEXUS did not accept the update request (HTTP ${res.status}); it is an older build. Quit it from the tray once, then start it again.`);
    return { asked: true, accepted: false };
  }
  log('Asked the running NEXUS to finish its current turn and quit…');
  let closed = false;
  for (let t = 0; t < waitMs; t += 500) {
    await sleep(500);
    try { await fetchImpl(`http://127.0.0.1:${hook.port}/health`, { signal: AbortSignal.timeout(400) }); } catch { closed = true; break; }
  }
  if (!closed) {
    log('NEXUS did not close within 30 seconds; it keeps running on the old program. Quit it from the tray to switch.');
    return { asked: true, accepted: true, closed: false };
  }
  if (profile === 'personal') {
    const q = run('schtasks', ['/query', '/tn', 'NEXUS', '/v', '/fo', 'LIST'], { encoding: 'utf8' });
    const prog = q.status === 0 ? taskProgram(q.stdout) : null;
    if (prog && prog.toLowerCase() === exe.toLowerCase()) {
      const r = run('schtasks', ['/run', '/tn', 'NEXUS'], { encoding: 'utf8' });
      log(r.status === 0 ? 'Started the new NEXUS through its login task.' : 'Could not start the login task; start NEXUS yourself.');
      return { asked: true, accepted: true, closed: true, started: r.status === 0 };
    }
  }
  log('NEXUS closed. Start the new build with `nexus start`.');
  return { asked: true, accepted: true, closed: true, started: false };
}
