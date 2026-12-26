// Windows does not tell `Words.tsx` from `words.ts` where an import says only "./Words", and Linux
// does. So the desktop's page can build here and fail there. This finds such names anywhere.

import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import path from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';

const root = path.join(path.dirname(fileURLToPath(import.meta.url)), '..');
const MODULE = /\.(ts|tsx|js|jsx|mjs)$/;

/** The names among `files` that Windows takes for one: whole paths, and what an import could mean. */
function clashes(files) {
  const known = new Map();
  const add = (kind, name, meant = name) => {
    const key = `${kind}:${meant.toLowerCase()}`;
    known.set(key, (known.get(key) ?? new Set()).add(name));
  };
  for (const file of files) {
    const parts = file.split('/');
    parts.forEach((_, at) => add('path', parts.slice(0, at + 1).join('/')));
    // An import leaves the ending out.
    if (MODULE.test(file)) add('module', file, file.replace(MODULE, ''));
  }
  return [...known.values()].filter((names) => names.size > 1).map((names) => [...names].sort());
}

test('two names that Windows takes for one are found', () => {
  assert.deepEqual(clashes(['a/Words.tsx', 'a/words.ts', 'b/words.ts']), [['a/Words.tsx', 'a/words.ts']]);
  assert.deepEqual(clashes(['a/x.css', 'A/y.css']), [['A', 'a']]);
  assert.deepEqual(clashes(['a/Viewer.tsx', 'a/viewer.css']), []);
});

test('no two files here have names that Windows takes for one', () => {
  const files = execFileSync('git', ['ls-files', '-z'], { cwd: root, encoding: 'utf8' }).split('\0').filter(Boolean);
  assert.deepEqual(clashes(files), []);
});
