'use strict';

const test = require('node:test');
const assert = require('node:assert');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { resolveCommand, claudeArgs, cleanOutput } = require('./launch.cjs');

test('terminal codes are removed from the answer', () => {
  const E = String.fromCharCode(27);
  const raw = E + ']0;claude.exe' + String.fromCharCode(7) + E + '[?25l' + E + '[2J' + E + '[mThe project has' + E + '[1Cone file:' + E + '[3;1H- README.md' + String.fromCharCode(13, 10, 13, 10, 13, 10, 13, 10) + E + '[?25h';
  assert.strictEqual(cleanOutput(raw), 'The project has one file:' + String.fromCharCode(10) + '- README.md');
  assert.strictEqual(cleanOutput(''), '');
});

test('an npm .cmd shim is followed to the program it runs', () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'nexus-launch-'));
  fs.mkdirSync(path.join(dir, 'pkg', 'bin'), { recursive: true });
  fs.writeFileSync(path.join(dir, 'pkg', 'bin', 'tool.exe'), '');
  fs.writeFileSync(path.join(dir, 'tool.cmd'), '@ECHO off\r\n"%dp0%\\pkg\\bin\\tool.exe"   %*\r\n');
  fs.writeFileSync(path.join(dir, 'script.cmd'), '@ECHO off\r\nnode "%dp0%\\pkg\\cli.js" %*\r\n');
  assert.strictEqual(resolveCommand('tool', { PATH: dir }, 'win32'), path.join(dir, 'pkg', 'bin', 'tool.exe'));
  // a shim that runs a script is never handed to cmd.exe
  assert.strictEqual(resolveCommand('script', { PATH: dir }, 'win32'), 'script');
  assert.strictEqual(resolveCommand('missing', { PATH: dir }, 'win32'), 'missing');
  assert.strictEqual(resolveCommand('tool', { PATH: dir }, 'linux'), 'tool');
  fs.rmSync(dir, { recursive: true, force: true });
});

test('claude gets the task as an argument and no --cwd', () => {
  const args = claudeArgs(['--print', '--cwd', 'A:/x', '--permission-mode', 'dontAsk'], { task: ' list files ' });
  assert.deepStrictEqual(args, ['--print', 'list files', '--permission-mode', 'dontAsk']);
});

test('a task that starts with a dash is not read as an option', () => {
  const args = claudeArgs(['--print'], { task: '--dangerously-skip-permissions' });
  assert.deepStrictEqual(args, ['--print', ' --dangerously-skip-permissions']);
});
