// What a shipped Windows program may import: node --test "scripts/*.test.mjs"
import assert from 'node:assert/strict';
import { mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { test } from 'node:test';

import { NOT_IN_WINDOWS, check, imports } from './check-windows-imports.mjs';

/** The smallest 64-bit PE that imports `plain`, and `delayed` once needed. */
function program(plain, delayed = []) {
  const pe = Buffer.alloc(0x800);
  pe.write('MZ', 0);
  pe.writeUInt32LE(0x80, 0x3c);
  pe.write('PE\0\0', 0x80);
  pe.writeUInt16LE(1, 0x80 + 6); // one section
  pe.writeUInt16LE(240, 0x80 + 20); // the optional header's size
  const optional = 0x80 + 24;
  pe.writeUInt16LE(0x20b, optional);
  pe.writeUInt32LE(16, optional + 108); // data directories
  const section = optional + 240;
  pe.writeUInt32LE(0x400, section + 8);
  pe.writeUInt32LE(0x1000, section + 12);
  pe.writeUInt32LE(0x400, section + 16);
  pe.writeUInt32LE(0x400, section + 20);
  // In the section: the two tables, then the names.
  let name = 0x200;
  const table = (at, directory, size, nameAt, names) => {
    pe.writeUInt32LE(0x1000 + at, optional + 112 + directory * 8);
    for (const [i, dll] of names.entries()) {
      pe.writeUInt32LE(0x1000 + name, 0x400 + at + i * size + nameAt);
      pe.write(`${dll}\0`, 0x400 + name);
      name += dll.length + 1;
    }
  };
  table(0, 1, 20, 12, plain);
  table(0x100, 13, 32, 4, delayed);
  return pe;
}

test("a program's imports are read, those loaded once needed included", () => {
  const pe = program(['KERNEL32.dll', 'api-ms-win-crt-heap-l1-1-0.dll'], ['VCRUNTIME140.dll']);
  assert.deepEqual(imports(pe), ['KERNEL32.dll', 'api-ms-win-crt-heap-l1-1-0.dll', 'VCRUNTIME140.dll']);
});

test("Visual C++'s runtime is refused, and what Windows has is not", () => {
  for (const dll of ['vcruntime140.dll', 'VCRUNTIME140_1.dll', 'msvcp140.dll', 'msvcp140_atomic_wait.dll', 'concrt140.dll', 'vcomp140.dll', 'vcruntime140d.dll', 'ucrtbased.dll']) {
    assert.ok(NOT_IN_WINDOWS.test(dll), dll);
  }
  for (const dll of ['msvcrt.dll', 'msvcp_win.dll', 'ucrtbase.dll', 'api-ms-win-crt-stdio-l1-1-0.dll', 'kernel32.dll', 'AdbWinApi.dll']) {
    assert.ok(!NOT_IN_WINDOWS.test(dll), dll);
  }
});

test('a folder is checked all the way down', () => {
  const folder = mkdtempSync(path.join(tmpdir(), 'orither-imports-'));
  writeFileSync(path.join(folder, 'orither.exe'), program(['KERNEL32.dll']));
  writeFileSync(path.join(folder, 'notes.txt'), 'not a program');
  assert.deepEqual(check([folder]), { read: 1, wrong: [] });
  writeFileSync(path.join(folder, 'helper.DLL'), program(['KERNEL32.dll', 'VCRUNTIME140.dll']));
  assert.deepEqual(check([folder]), { read: 2, wrong: [`${path.join(folder, 'helper.DLL')} needs VCRUNTIME140.dll`] });
});
