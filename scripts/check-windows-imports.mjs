#!/usr/bin/env node
// Fails if a program or DLL Orither ships for Windows needs Visual C++'s runtime, which a clean
// Windows does not have: such a program ends at once, with nothing said (0xC0000135). The build
// machines have the runtime, so running a program there shows nothing; its import table does.
//
//   node scripts/check-windows-imports.mjs <file or folder>...
//
// The Universal CRT (ucrtbase.dll, api-ms-win-crt-*) is part of Windows 10 and 11, and both
// orither.exe and Android's adb use it, so it is not counted.

import { readFileSync, readdirSync, statSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

/** What comes with Visual C++ and not with Windows, and the runtimes only a developer has. */
export const NOT_IN_WINDOWS = /^((vcruntime|msvcp|concrt|vcomp|vccorlib)\d+\w*|ucrtbased|msvcrtd)\.dll$/i;

/** The names of the DLLs a PE file imports, those loaded only once needed included. */
export function imports(pe) {
  if (pe.toString('latin1', 0, 2) !== 'MZ') throw new Error('not a Windows program');
  const header = pe.readUInt32LE(0x3c);
  if (pe.toString('latin1', header, header + 4) !== 'PE\0\0') throw new Error('not a Windows program');
  const sectionCount = pe.readUInt16LE(header + 6);
  const optional = header + 24;
  const wide = pe.readUInt16LE(optional) === 0x20b;
  const directories = optional + (wide ? 112 : 96);
  const directoryCount = pe.readUInt32LE(directories - 4);
  const sections = [];
  for (let i = 0, at = optional + pe.readUInt16LE(header + 20); i < sectionCount; i++, at += 40) {
    const size = Math.max(pe.readUInt32LE(at + 8), pe.readUInt32LE(at + 16));
    sections.push({ start: pe.readUInt32LE(at + 12), size, raw: pe.readUInt32LE(at + 20) });
  }
  const offset = (address) => {
    const section = sections.find((s) => address >= s.start && address < s.start + s.size);
    if (!section) throw new Error('an address outside every section');
    return address - section.start + section.raw;
  };
  const names = [];
  // The import table and the delay-load table: their number, the size of an entry, and where in
  // an entry the DLL's name is.
  for (const [directory, size, nameAt] of [[1, 20, 12], [13, 32, 4]]) {
    if (directory >= directoryCount) continue;
    const table = pe.readUInt32LE(directories + directory * 8);
    if (!table) continue;
    for (let entry = offset(table); ; entry += size) {
      const name = pe.readUInt32LE(entry + nameAt);
      if (!name) break;
      const start = offset(name);
      names.push(pe.toString('latin1', start, pe.indexOf(0, start)));
    }
  }
  return names;
}

/** Every program and DLL at `where`, a file or a folder. */
function programs(where) {
  if (!statSync(where).isDirectory()) return [where];
  return readdirSync(where, { recursive: true })
    .map((name) => path.join(where, name))
    .filter((file) => /\.(exe|dll)$/i.test(file) && statSync(file).isFile());
}

/** What is wrong with the programs at `places`, one line each, and how many were read. */
export function check(places) {
  const files = places.flatMap(programs);
  const wrong = [];
  for (const file of files) {
    const needs = imports(readFileSync(file)).filter((name) => NOT_IN_WINDOWS.test(name));
    if (needs.length) wrong.push(`${file} needs ${needs.join(', ')}`);
  }
  return { read: files.length, wrong };
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const { read, wrong } = check(process.argv.slice(2));
  for (const line of wrong) console.error(line);
  if (!read) console.error('No program or DLL to check.');
  if (wrong.length || !read) process.exit(1);
  console.log(`${read} programs and DLLs need nothing a clean Windows lacks.`);
}
