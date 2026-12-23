#!/usr/bin/env node
// Docs site gate: GitHub Pages builds docs/ with Jekyll, which reads {{ ... }} and {% ... %} in Markdown as template
// code, also inside code blocks. One bad expression stops the whole site (it did, 2026-11-25 to 2026-12-21).
// Text like that must sit between {% raw %} and {% endraw %}.
//
// Usage: node scripts/check-docs-liquid.mjs [--selftest]   (exit 1 on violation)
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..');

/** Line numbers with a template tag outside a complete raw block. */
export function strayTags(text) {
  // Blank out raw blocks but keep their line breaks, so the reported numbers stay right.
  const rest = text.replace(/\{%-?\s*raw\s*-?%\}[\s\S]*?\{%-?\s*endraw\s*-?%\}/g, m => m.replace(/[^\n]/g, ' '));
  return rest.split('\n').flatMap((line, i) => (/\{\{|\{%/.test(line) ? [i + 1] : []));
}

if (process.argv.includes('--selftest')) {
  const cases = [
    ['plain { a: 1 } text', []],
    ['a\nstyle={{ width: 60 }}', [2]],
    ['a\n{% if x %}', [2]],
    ['{% raw %}\nstyle={{ a }}\n{% endraw %}\nok', []],
    ['{% raw %}\n{{ a }}\n{% endraw %}\n{{ b }}', [4]],
    ['{% raw %}\n{{ a }}', [1, 2]], // never closed
  ];
  for (const [text, want] of cases) {
    const got = strayTags(text);
    if (JSON.stringify(got) !== JSON.stringify(want)) {
      console.error(`selftest failed for ${JSON.stringify(text)}: got ${got}, want ${want}`);
      process.exit(1);
    }
  }
  console.log('docs template tags selftest OK');
  process.exit(0);
}

const files = execFileSync('git', ['ls-files', '-z', '--', 'docs'], { cwd: ROOT, encoding: 'utf8', maxBuffer: 1 << 26 })
  .split('\0').filter(f => /\.(md|markdown)$/i.test(f) && existsSync(join(ROOT, f)));
const bad = files.flatMap(f => strayTags(readFileSync(join(ROOT, f), 'utf8')).map(n => `${f}:${n}`));
if (bad.length) {
  console.error(`Template tags outside a raw block stop the docs site build:\n  ${bad.join('\n  ')}`);
  console.error('Put {% raw %} on a line before the text and {% endraw %} after it.');
  process.exit(1);
}
console.log(`docs template tags OK (${files.length} Markdown files)`);
