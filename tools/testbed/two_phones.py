#!/usr/bin/env python3
"""Links two stand-in phones with a test copy of Orither and checks that neither gets what is
meant for the other. It says what held and what did not, and ends with 1 if anything did not.

    two_phones.py <orither binary> [stand_in binary]

The binary has its window built in (--features tauri/custom-protocol). The copy runs in
desktop.sh, whose variables name its display and state folder. What was in that profile goes.
"""
import json
import os
import re
import shutil
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
STATE = Path(os.environ.get("ORITHER_TESTBED", Path.home() / ".cache/orither-testbed")) / "desktop"
DISPLAY = f":{os.environ.get('ORITHER_TESTBED_DISPLAY', '96')}"
PROFILE, PHONES, APP = STATE / "profile", STATE / "phones", "dev.orither.desktop"
SOON = 40
# Both have a file of that address, each its own.
COPIED = {"files": [{"uri": "content://media/1", "mime": "text/plain", "name": "copied.txt", "size": 6}]}
COPY = """
import sys, gi
gi.require_version("Gdk", "3.0")
gi.require_version("Gtk", "3.0")
from gi.repository import Gdk, GLib, Gtk
board = Gtk.Clipboard.get(Gdk.SELECTION_CLIPBOARD)
board.set_text(sys.argv[1], -1)
GLib.timeout_add_seconds(4, Gtk.main_quit)
Gtk.main()
"""

failed = []


def check(what, held):
    print("held  " if held else "BROKEN", what, flush=True)
    if not held:
        failed.append(what)


def until(true):
    ends = time.monotonic() + SOON
    while time.monotonic() < ends:
        if true():
            return True
        time.sleep(0.5)
    return False


class Phone:
    def __init__(self, stand_in, name):
        self.stand_in, self.name, self.folder, self.runs = stand_in, name, PHONES / name[-1], None
        (self.folder / "files").mkdir(parents=True)
        (self.folder / "copied").write_text(f"from {name[-1]}")
        (self.folder / "files/list.txt").write_text(name)
        self.log = self.folder / "log"

    def begin(self, *steps):
        self.end()
        self.runs = subprocess.Popen([self.stand_in, self.folder, "called", self.name, *steps], stdout=self.log.open("a"), stderr=subprocess.STDOUT)
        return self.runs

    def end(self):
        if self.runs and self.runs.poll() is None:
            self.runs.terminate()
            self.runs.wait()

    def heard(self, words):
        return words in self.log.read_text()


def desktop(*args):
    subprocess.run([HERE / "desktop.sh", *args], check=True)


def main(orither, stand_in="target/debug/examples/stand_in"):
    shutil.rmtree(PROFILE, ignore_errors=True)
    shutil.rmtree(PHONES, ignore_errors=True)
    config, data = PROFILE / "config" / APP, PROFILE / "data" / APP
    config.mkdir(parents=True)
    data.mkdir(parents=True)
    # Without the mark, the first start would take the links away with all else it finds.
    (data / "data-form").write_text("1\n")
    one, other = phones = [Phone(stand_in, name) for name in ("Phone A", "Phone B")]
    for phone in phones:
        phone.begin("link", data).wait(timeout=SOON)
    ids = {peer["device"]["name"]: peer["id"] for peer in json.loads((data / "peers.json").read_text())}
    (config / "selected-phone.json").write_text(json.dumps(ids[one.name]))
    (config / "ai-control.json").write_text("true")
    (config / "ai-tools.json").write_text(json.dumps({"files_delete": "allow"}))

    def ask(tool, **arguments):
        """What an AI tool gets: whether it worked, and the words."""
        command = [HERE / "mcp.py", "--show", "--call", tool, json.dumps(arguments), "--", HERE / "desktop.sh", "mcp", orither]
        said = subprocess.run(command, capture_output=True, text=True).stdout
        found = re.search(rf"^{tool}: (tool error )?after [\d.]+ s: (.*)", said, re.S | re.M)
        return (not found[1], found[2].strip()) if found else (False, "")

    def linked():
        worked, words = ask("phones_list")
        return {phone["name"]: phone for phone in json.loads(words)} if worked else {}

    def online(phone):
        return linked().get(phone.name, {}).get("connected") is True

    def copy(text):
        subprocess.run([sys.executable, "-c", COPY, text], env={**os.environ, "DISPLAY": DISPLAY, "GDK_BACKEND": "x11", "XDG_CONFIG_HOME": PROFILE / "config"}, check=True)

    try:
        desktop("start", orither)
        one.begin("wait", "900")
        assert until(lambda: online(one)), "the first phone did not connect"
        other.begin("wait", "1", "say", "clipboard", "changed", json.dumps(COPIED), "wait", "900")
        assert until(lambda: online(other)), "the second phone did not connect"

        taken = PROFILE / "cache" / APP / "clipboard"
        until(lambda: any(taken.glob("*/copied.txt")))
        came = [file.read_text() for file in taken.glob("*/copied.txt")]
        check(f"what was copied on {other.name} is read from there: {came}", came == ["from B"] and not one.heard("clipboard/read"))
        copy("for the phone in focus")
        check(f"what is copied here goes to {one.name}", until(lambda: one.heard('clipboard/set {"text":"for the phone in focus"}')))
        check("and to no other", not other.heard("clipboard/set"))

        one.end()
        assert until(lambda: not online(one)), "the first phone did not go"
        copy("while it is away")
        check(f"while {one.name} is away, what is copied here goes nowhere", not other.heard("clipboard/set"))
        for tool in ("files_list", "files_delete"):
            worked, words = ask(tool, path="/stand-in" if tool == "files_list" else "/stand-in/list.txt")
            check(f"{tool} meant for it says so: {words}", not worked and words == f"{one.name} is not connected.")
        check(f"and {other.name} keeps its file", (other.folder / "files/list.txt").exists() and not other.heard("deletes"))
        worked, words = ask("files_list", path="/stand-in", phone=other.name)
        check(f"{other.name} still answers by its name", worked and "list.txt" in words)
        check(f"{one.name} stays in focus", linked()[one.name]["in_focus"])

        one.begin("unlink")
        until(lambda: one.name not in linked())
        check(f"once {one.name} is unlinked, {other.name} is in focus", linked().get(other.name, {}).get("in_focus") is True)
        check("and is remembered", json.loads((config / "selected-phone.json").read_text()) == ids[other.name])
    finally:
        for phone in phones:
            phone.end()
        desktop("stop")
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main(*sys.argv[1:]) if len(sys.argv) in (2, 3) else sys.exit(__doc__)
