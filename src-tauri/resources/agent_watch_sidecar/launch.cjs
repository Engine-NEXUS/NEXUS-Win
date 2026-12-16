// How a coding agent is actually started on Windows. Pure helpers, no dependencies.
'use strict';

const fs = require('fs');
const path = require('path');

/**
 * The program behind a command name. npm installs `name.cmd`, which the terminal library cannot start; when that
 * file just runs an .exe, return the .exe. Anything else is returned unchanged (and fails loudly at start).
 */
function resolveCommand(name, env, platform = process.platform) {
  if (platform !== 'win32') return name;
  const dirs = String(env.PATH || env.Path || '').split(';').filter(Boolean);
  for (const dir of dirs) {
    const exe = path.join(dir, `${name}.exe`);
    if (fs.existsSync(exe)) return exe;
    const cmd = path.join(dir, `${name}.cmd`);
    if (!fs.existsSync(cmd)) continue;
    const match = fs.readFileSync(cmd, 'utf8').match(/"%(?:~dp0|dp0%)\\?([^"]+\.exe)"/i);
    if (match) {
      const target = path.join(dir, match[1]);
      if (fs.existsSync(target)) return target;
    }
    return name;
  }
  return name;
}

/**
 * Claude Code has no `--cwd` option (the terminal already starts in the project folder), and in print mode it takes
 * the task as an argument, not as typed input.
 */
function claudeArgs(args, config) {
  const out = [];
  for (let i = 0; i < args.length; i += 1) {
    if (args[i] === '--cwd') {
      i += 1;
      continue;
    }
    out.push(args[i]);
  }
  const task = config && typeof config.task === 'string' ? config.task.trim() : '';
  const at = out.indexOf('--print');
  if (task && at >= 0) out.splice(at + 1, 0, task.startsWith('-') ? ` ${task}` : task);
  return out;
}

/** Terminal output as plain text: colours, window titles and cursor moves removed. */
function cleanOutput(raw) {
  const ESC = String.fromCharCode(27);
  const BEL = String.fromCharCode(7);
  return String(raw || '')
    .replace(new RegExp(ESC + '\\][^' + BEL + ']*(?:' + BEL + '|' + ESC + '\\\\)', 'g'), '')
    .replace(new RegExp(ESC + '\\[(\\d*)C', 'g'), (_, n) => ' '.repeat(Math.min(Number(n) || 1, 40)))
    .replace(new RegExp(ESC + '\\[\\d*(?:;\\d*)?[Hf]', 'g'), '\n')
    .replace(new RegExp(ESC + '\\[[0-9;?<>=]*[A-Za-z]', 'g'), '')
    .replace(new RegExp(ESC + '[=>()][A-Z0-9]?', 'g'), '')
    .replace(/\r\n/g, '\n')
    .replace(/\r/g, '\n')
    .replace(/[\u0000-\u0008\u000b-\u001f]/g, '')
    .split('\n')
    .map((line) => line.replace(/\s+$/, ''))
    .join('\n')
    .replace(/\n{3,}/g, '\n\n')
    .trim();
}

module.exports = { resolveCommand, claudeArgs, cleanOutput };
