#!/usr/bin/env node
// Finishes the AppImage that Tauri packs, for systems with newer libraries than its own. The release
// workflow runs it right after `tauri build`.
//
//   node scripts/appimage.mjs target/release/bundle/appimage
//
// Orither runs with the image's libraries, and what it starts got them too. A newer system's bash
// ends at once on the image's older readline ("undefined symbol: rl_trim_arg_from_keyseq"), so
//
// - an update did not start again: the new image's launcher, AppRun, is a bash script, and the
//   version it replaced handed its libraries over. A small program that needs no library is AppRun
//   now, and runs the script without them. That also helps every version that is out already.
// - links and files did not open, or opened in a program that broke: xdg-open is a shell script.
//   The same program is the image's xdg-open, and hands over to the computer's without all that.

import { execFileSync, spawnSync } from 'node:child_process';
import { chmodSync, copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, renameSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { homedir, tmpdir } from 'node:os';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const PROGRAM = path.join(path.dirname(fileURLToPath(import.meta.url)), 'appimage', 'outside.rs');

const SHELL = '#! /usr/bin/env bash';
const START = 'exec "$this_dir"/AppRun.wrapped "$@"';
/** Someone's own libraries, as a driver's, go on to Orither once bash has nothing left to start. */
const HAND_OVER = `if [ -n "\${ORITHER_LIBRARIES-}" ]; then
    export LD_LIBRARY_PATH="$ORITHER_LIBRARIES"
    unset ORITHER_LIBRARIES
fi`;

/** The launcher linuxdeploy writes, for the program that runs before it. */
export function launcher(written) {
  const lines = written.split('\n');
  const starts = lines.filter((line) => line === START).length;
  if (lines[0] !== SHELL || starts !== 1 || written.includes('ORITHER_LIBRARIES')) {
    throw new Error("The AppImage's AppRun is not the one this knows. Look at it, and at scripts/appimage.mjs.");
  }
  return lines.map((line) => (line === START ? `${HAND_OVER}\n\n${line}` : line)).join('\n');
}

/** Builds appimage/outside.rs, with everything it needs in it. */
export function build(file) {
  const flags = ['-C', 'target-feature=+crt-static', '-C', 'panic=abort', '-C', 'strip=symbols', '-C', 'opt-level=s', '-C', 'lto=fat'];
  execFileSync('rustc', ['--edition', '2024', '--crate-name', 'outside', ...flags, '-o', file, PROGRAM], { stdio: 'inherit' });
}

function only(folder, ending) {
  const found = readdirSync(folder).filter((name) => name.endsWith(ending));
  if (found.length !== 1) throw new Error(`${folder} should have one ${ending}, and has ${found.length}`);
  return path.join(folder, found[0]);
}

function pack(folder, image) {
  // The tool Tauri packed it with a moment ago.
  const tool = path.join(process.env.XDG_CACHE_HOME || path.join(homedir(), '.cache'), 'tauri', 'linuxdeploy-plugin-appimage.AppImage');
  if (!existsSync(tool)) throw new Error(`There is no ${tool}, which Tauri downloads. Run the build again.`);
  const packed = path.join(path.dirname(image), 'packed.AppImage');
  execFileSync(tool, ['--appdir', folder], { env: { ...process.env, OUTPUT: packed, LDAI_OUTPUT: packed, ARCH: 'x86_64', APPIMAGE_EXTRACT_AND_RUN: '1' }, stdio: 'inherit' });
  renameSync(packed, image);
}

/** Libraries no program can load, where an older image had its own. Only a program without any starts with them. */
export function brokenLibraries(folder) {
  const old = path.join(folder, '.mount_Orither', 'usr', 'lib');
  mkdirSync(old, { recursive: true });
  for (const name of ['libc.so.6', 'libgcc_s.so.1', 'libreadline.so.8', 'libtinfo.so.6', 'libsystemd.so.0']) writeFileSync(path.join(old, name), '');
  return old;
}

/** Starts the image as a version with other libraries does after an update. */
function check(image) {
  const folder = mkdtempSync(path.join(tmpdir(), 'orither-appimage-'));
  try {
    const env = { ...process.env, LD_LIBRARY_PATH: brokenLibraries(folder), APPIMAGE_EXTRACT_AND_RUN: '1' };
    if (spawnSync('bash', ['-c', 'true'], { env }).status === 0) throw new Error('bash starts with broken libraries here, so this would show nothing');
    // Needs no screen, and loads the image's GStreamer.
    execFileSync(image, ['--look-through-plugins'], { env, stdio: 'inherit' });
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
}

function main([bundle]) {
  if (!bundle) throw new Error('Usage: node scripts/appimage.mjs <the folder with the .AppImage and its .AppDir>');
  const folder = only(bundle, '.AppDir');
  const image = only(bundle, '.AppImage');
  const before = statSync(image).size;

  const appRun = path.join(folder, 'AppRun');
  const script = path.join(folder, 'AppRun.sh');
  const opener = path.join(folder, 'usr', 'bin', 'xdg-open');
  if (existsSync(opener)) throw new Error(`${opener} is there already`);
  writeFileSync(script, launcher(readFileSync(appRun, 'utf8')));
  chmodSync(script, 0o755);
  // linuxdeploy's own AppRun may be a link, and what it leads to stays as it is.
  rmSync(appRun);
  build(appRun);
  copyFileSync(appRun, opener);

  pack(folder, image);
  check(image);
  console.log(`${path.basename(image)}: ${before} bytes, now ${statSync(image).size}. It starts with any libraries.`);
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) {
  try {
    main(process.argv.slice(2));
  } catch (error) {
    console.error(`::error::${error.message}`);
    process.exit(1);
  }
}
