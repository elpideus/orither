#!/usr/bin/env node
// The body of a GitHub release, in Markdown: what changed since the previous release, then how to
// install it. The release workflow publishes it with the release, and the "What's changed" part
// also goes into latest.json, where the app's Updates settings show it.
//
//   node scripts/release-notes.mjs v0.2.0            the whole body
//   node scripts/release-notes.mjs v0.2.0 --changes  only the list of changes
//
// The changes are the subjects of the commits since the previous release (every commit up to the
// tag, for the first release), leaving out the "Release v..." commits that only set the version.
// A pre-release counts from the previous v* tag of any kind. A stable release counts from the
// previous stable one, so it also lists what its pre-releases already shipped: installed apps only
// follow stable releases and never saw those.
//
// A release with more commits than anybody reads says it in its own words instead, in
// docs/release-notes/changes/<version>.md: one point per line, and "### " headings if it likes.
//
// What people must know before they update goes in docs/release-notes/<version>.md, one point per
// line. It comes first, under "Before you update", and first among the changes too, which is what
// the Updates settings of the version being replaced show before it installs. A pre-release uses
// its stable version's file.

import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

import { SEMVER } from './version.mjs';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const REPO = 'https://github.com/elpideus/orither';

function git(...args) {
  return execFileSync('git', args, { cwd: root, encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] }).trimEnd();
}

function fail(message) {
  console.error(message);
  process.exit(1);
}

const NOTES = path.join(root, 'docs', 'release-notes');

/** The points to read before updating to `version`, each as a Markdown list item. */
export function noticeFor(version, folder = NOTES) {
  const file = [version, version.split('-')[0]].map((name) => path.join(folder, `${name}.md`)).find(existsSync);
  if (!file) return [];
  return readFileSync(file, 'utf8')
    .split('\n')
    .map((line) => line.trim())
    .filter(Boolean)
    .map((line) => (line.startsWith('- ') || line.startsWith('#') ? line : `- ${line}`));
}

/** What changed in `version` in its own words, as Markdown, if it has any. */
export const changesFor = (version, folder = path.join(NOTES, 'changes')) =>
  // A list after a heading, and a heading after a list, need an empty line between them.
  noticeFor(version, folder).flatMap((line, index) => (line.startsWith('#') ? [...(index ? [''] : []), line, ''] : [line]));

/** The release before `tag`: the previous v* tag for a pre-release, the previous stable one otherwise. */
function previousTag(tag) {
  const exclude = tag.includes('-') ? [] : ['--exclude', 'v*-*'];
  try {
    return git('describe', '--tags', '--abbrev=0', '--match', 'v*', ...exclude, `${tag}^`);
  } catch {
    // No earlier such tag, or the tag is on the very first commit, which has no parent.
    return null;
  }
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) main();

function main() {
const tag = process.argv[2];
if (!tag || !tag.startsWith('v') || !SEMVER.test(tag.slice(1))) {
  fail('Usage: node scripts/release-notes.mjs v<version> [--changes]');
}
const onlyChanges = process.argv.includes('--changes');

try {
  git('rev-parse', '--verify', '--quiet', `refs/tags/${tag}`);
} catch {
  fail(`There is no tag ${tag}`);
}

const previous = previousTag(tag);
const subjects = git('log', '--format=%s', previous ? `${previous}..${tag}` : tag)
  .split('\n')
  .map((subject) => subject.trim())
  .filter((subject) => subject && !subject.startsWith('Release v'));
const listed = subjects.length ? subjects.map((subject) => `- ${subject}`) : ['- No changes besides the version.'];
const written = changesFor(tag.slice(1));
const changes = written.length ? written : listed;
const notice = noticeFor(tag.slice(1));
const before = notice.length ? ['## Before you update', '', ...notice, ''] : [];

if (onlyChanges) {
  process.stdout.write(`${[...notice, ...changes].join('\n')}\n`);
  process.exit(0);
}

const compare = previous ? [`**Full changelog:** ${REPO}/compare/${previous}...${tag}`, ''] : [];
// One line per paragraph: GitHub shows every line break in a release body.
const install = [
  '| | Download |',
  '| --- | --- |',
  '| **Windows** 10 or 11 | `Orither-Setup-x64.exe`. Run it; no administrator rights needed. |',
  '| **Linux**, any distribution | `Orither-x86_64.AppImage`. Make it executable and run it. |',
  '| **Debian, Ubuntu** and derivatives | `orither_amd64.deb` |',
  '| **Fedora, openSUSE** and derivatives | `orither.x86_64.rpm` |',
  '| **Android** 10 or newer | Nothing to download: plug the phone in, and Orither on the computer installs its app. |',
  '',
  'Orither on the computer updates itself: it downloads new versions in the background and installs them when it restarts.',
  'It updates the Android app too. By hand, install `Orither-android-arm64.apk` from the computer; `Orither-android-arm64-basic.apk` is for a download on the phone itself, and can do only part until the computer installs the rest over a cable.',
  '`SHA256SUMS` lists every file\'s checksum.',
];

process.stdout.write([...before, "## What's changed", '', ...changes, '', ...compare, '## Install', '', ...install, ''].join('\n'));
}
