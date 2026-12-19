import test from 'node:test';
import assert from 'node:assert/strict';
import {
  talonKeyToChord, keycutKeyToChord, isRiskyChord, safetyFor, parseTalonApps, parseTalonActions,
  talonIdAndLabel, parseKeycut, textIdAndLabel, buildActions, blockedExes, harvestTalon, promote,
} from './harvest-app-shortcuts.mjs';

test('Talon keys become our chords; sequences, cmd and shifted symbols are refused', () => {
  assert.deepEqual(talonKeyToChord('ctrl-shift-tab'), { chord: 'Ctrl+Shift+Tab' });
  assert.deepEqual(talonKeyToChord('shift-ctrl-0'), { chord: 'Ctrl+Shift+0' }, 'modifier order is canonical');
  assert.deepEqual(talonKeyToChord('alt-shift-down'), { chord: 'Alt+Shift+Down' });
  assert.deepEqual(talonKeyToChord('f6'), { chord: 'F6' });
  assert.deepEqual(talonKeyToChord('escape'), { chord: 'Esc' });
  assert.deepEqual(talonKeyToChord('ctrl-pagedown'), { chord: 'Ctrl+PageDown' });
  assert.deepEqual(talonKeyToChord('-'), { chord: '-' });
  assert.deepEqual(talonKeyToChord('ctrl--'), { chord: 'Ctrl+-' });
  assert.deepEqual(talonKeyToChord('+'), { chord: 'Shift+Plus' }, '+ needs Shift on a US layout');
  assert.deepEqual(talonKeyToChord('ctrl-\\'), { chord: 'Ctrl+\\' });
  assert.deepEqual(talonKeyToChord('super-d'), { chord: 'Win+D' });
  assert.match(talonKeyToChord('ctrl-k ctrl-w').error, /sequence/);
  assert.match(talonKeyToChord('cmd-p').error, /cmd/);
  assert.match(talonKeyToChord('ctrl-ctrl-f').error, /duplicate/);
  assert.match(talonKeyToChord('tab:2').error, /cannot be sent/);
});

test('keycut keys: Windows column, + and - main keys, sequences refused', () => {
  assert.deepEqual(keycutKeyToChord('Ctrl-Shift-+'), { chord: 'Ctrl+Shift+Plus' });
  assert.deepEqual(keycutKeyToChord('Ctrl-Shift--'), { chord: 'Ctrl+Shift+-' });
  assert.deepEqual(keycutKeyToChord('Ctrl-b'), { chord: 'Ctrl+B' });
  assert.deepEqual(keycutKeyToChord('+'), { chord: 'Shift+Plus' });
  assert.deepEqual(keycutKeyToChord('-'), { chord: '-' });
  assert.deepEqual(keycutKeyToChord('Enter'), { chord: 'Enter' });
  assert.deepEqual(keycutKeyToChord('s'), { chord: 'S' });
  assert.match(keycutKeyToChord('gn').error, /sequence/);
  assert.match(keycutKeyToChord('#').error, /cannot be sent/);
  assert.match(keycutKeyToChord('⌘--b').error, /macOS/);
});

test('risky chords and confirm words are never safe', () => {
  for (const c of ['Enter', 'Ctrl+Enter', 'Shift+Delete', 'Alt+F4']) assert.ok(isRiskyChord(c), c);
  for (const c of ['F4', 'Ctrl+F4', 'Ctrl+K', 'Delete+X'.split('+')[1]]) assert.ok(!isRiskyChord(c), c);
  assert.equal(safetyFor('open_channel_picker', 'open channel picker', 'Ctrl+K'), 'safe');
  assert.equal(safetyFor('send_message', 'send message', 'Ctrl+Shift+S'), 'confirm');
  assert.equal(safetyFor('removes_from_current_view_and_next', 'removes from current view', ']'), 'confirm', 'word stems');
  assert.equal(safetyFor('x', 'archiving', 'X'), 'confirm');
  assert.equal(safetyFor('go_forward', 'go forward', 'Alt+Right'), 'safe', 'navigation, not forwarding');
  assert.equal(safetyFor('forward', 'forward', 'F'), 'confirm');
  assert.equal(safetyFor('quote', 'format a block of text as quote', 'Ctrl+Shift+9'), 'safe', 'block of text');
  assert.equal(safetyFor('block_user', 'block user', 'Ctrl+B'), 'confirm');
  assert.equal(safetyFor('find_next', 'next find', 'Enter'), 'confirm', 'Enter is always confirm');
});

test('Talon app definitions give Windows exes and web hosts, never mac/linux-only exes', () => {
  const src = `mod.apps.slack = r"""
os: windows
and app.name: Slack
os: windows
and app.exe: /^slack\\.exe$/i
"""
apps.slack = """
tag: browser
browser.host: app.slack.com
"""
apps.discord = "app.name: Discord.exe"
mod.apps.notepad_plus_plus = r"""
os: windows
and app.exe: /^notepad\\+\\+\\.exe$/i
"""
mod.apps.linuxonly = """
os: linux
and app.exe: /^linuxthing$/i
"""`;
  const d = parseTalonApps(src);
  assert.deepEqual(d.exes, ['discord.exe', 'notepad++.exe', 'slack.exe']);
  assert.deepEqual(d.domains, ['app.slack.com']);
});

test('Talon actions: one key press only, per-context OS filter, Windows file wins', () => {
  const src = `ctx = Context()
ctx.matches = r"""
app: obsidian
"""
mac_ctx = Context()
mac_ctx.matches = r"""
os: mac
app: obsidian
"""

@mod.action_class
class Actions:
    def palette():
        """Open the palette"""
        actions.key("ctrl-p")

@mac_ctx.action_class("user")
class MacActions:
    def mac_only():
        actions.key("ctrl-x")

@ctx.action_class("user")
class UserActions:
    def two_steps():
        actions.key("escape")
        actions.key("enter")

    def with_arg(n: int):
        actions.key("ctrl-g")

    def swap_up():
        actions.key("alt-up")

def helper():
    actions.key("f9")
`;
  const { actions, skipped } = parseTalonActions(src, 'apps/obsidian/obsidian.py');
  assert.deepEqual(actions.map((a) => a.name), ['palette', 'swap_up'], 'mac context and module-level helpers are skipped');
  assert.deepEqual(skipped.map((s) => s.reason).sort(), ['does more than one key press', 'takes an argument']);
  assert.deepEqual(parseTalonActions(src, 'apps/x/x_mac.py').actions, [], 'mac files are skipped');
});

test('labels read like speech', () => {
  assert.deepEqual(talonIdAndLabel('messaging_unread_next', 'slack'), { id: 'unread_next', label: 'next unread' });
  assert.deepEqual(talonIdAndLabel('slack_open_threads', 'slack'), { id: 'open_threads', label: 'open threads' });
  assert.deepEqual(textIdAndLabel('Bold all or some of your message.'), { id: 'bold_all_or_some', label: 'bold all or some' });
  assert.deepEqual(textIdAndLabel('Go to Notifications.'), { id: 'go_to_notifications', label: 'go to notifications' });
});

test('keycut YAML subset with folded actions and quoted keys', () => {
  const rows = parseKeycut(`Font:
- action: Bold your message.
  keys: [Ctrl-b, ⌘--b]
- action: >
    Indent text further.
    Click the Align icon.
  keys: ['Ctrl-]', '⌘--]']
`);
  assert.deepEqual(rows, [
    { action: 'Bold your message.', win: 'Ctrl-b' },
    { action: 'Indent text further. Click the Align icon.', win: 'Ctrl-]' },
  ]);
});

test('a chord bound to two actions is dropped for both, with a reason', () => {
  const report = [];
  const actions = buildActions([
    { app: 'd', id: 'mark_channel_read', label: 'mark channel read', chord: 'Esc' },
    { app: 'd', id: 'decline_call', label: 'decline call', chord: 'Esc' },
    { app: 'd', id: 'toggle_pins', label: 'toggle pins', chord: 'Ctrl+P' },
  ], report);
  assert.deepEqual(Object.keys(actions), ['toggle_pins']);
  assert.equal(report.length, 2);
  assert.match(report[0].reason, /Esc is also bound to decline_call/);
});

test('browsers, terminals and password managers are never pack targets', () => {
  const seed = { families: { browser: { exes: ['brave.exe'] }, console: { exes: ['cmd.exe'], no_global: true }, notepad: { exes: ['notepad.exe'] } } };
  const b = blockedExes(seed);
  for (const e of ['brave.exe', 'cmd.exe', '1password.exe', 'bitwarden.exe']) assert.ok(b.has(e), e);
  assert.ok(!b.has('notepad.exe'));
  const lock = { sha: 'abcdef0123456789', licence: 'MIT', apps: [{ app: 'term', display: 'T', files: ['t.py'] }] };
  const read = () => `mod.apps.term = r"""
os: windows
and app.exe: /^cmd\\.exe$/i
"""
@mod.action_class
class A:
    def go():
        actions.key("ctrl-k")
`;
  const { packs, dropped } = harvestTalon(lock, read, seed);
  assert.equal(packs.length, 0, 'a pack whose only exe is blocked is not produced');
  assert.ok(dropped.some((d) => /browser, terminal or password manager/.test(d.reason)));
});

test('promotion needs a checked note and replaces an older copy', () => {
  const cand = { packs: [{ app: 'slack', checked: 'not checked live', actions: {} }] };
  const seed = { version: 1, packs: [{ app: 'slack', checked: 'old', actions: {} }, { app: 'zed', checked: 'x', actions: {} }] };
  assert.throws(() => promote(cand, seed, 'slack', ''), /--checked/);
  assert.throws(() => promote(cand, seed, 'nope', 'ok'), /no candidate/);
  const out = promote(cand, seed, 'slack', 'pressed 10 chords in Slack 4.41 on 2026-12-17');
  assert.deepEqual(out.packs.map((p) => [p.app, p.checked]), [['slack', 'pressed 10 chords in Slack 4.41 on 2026-12-17'], ['zed', 'x']]);
});
