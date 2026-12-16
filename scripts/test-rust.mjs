// Runs the Rust library tests with the same environment the contributor build uses. A bare `cargo test` fails on this
// project (build.rs needs TAURI_CONFIG), which is why changes were once shipped with their tests never run.
// Usage: node scripts/test-rust.mjs [test-name-filter ...]
// Some tests start real command windows: pass a filter, or warn whoever is at the screen before a full run.
import { configuration } from './contributor-cli.mjs';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { dirname, join, resolve } from 'node:path';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const cfg = configuration(root, { profile: 'contributor', admin: false });
const env = {
  ...process.env,
  CARGO_TARGET_DIR: process.env.CARGO_TARGET_DIR || join(root, 'src-tauri', 'target-check'),
  TAURI_CONFIG: JSON.stringify(cfg.config),
  NEXUS_MANAGED_PYTHON: cfg.python,
  NEXUS_PROFILE: 'contributor',
};
const filters = process.argv.slice(2);
const r = spawnSync('cargo', ['test', '--lib', '--features', 'custom-protocol,contributor', '--', ...filters], {
  cwd: join(root, 'src-tauri'), env, stdio: 'inherit',
});
process.exit(r.status ?? 1);
