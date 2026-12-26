#!/usr/bin/env python3
"""A USB cable between Orither and a test emulator that can really be pulled out.

An emulator is not on USB, and adb's server does not let go of one: `adb disconnect` leaves it listed,
and an emulator tells the server at its ANDROID_ADB_SERVER_PORT of itself each time it starts. So a test
that only empties Orither's list of USB devices still has adb on the phone, and proves nothing about a
phone without its cable. This is a relay between Orither's adb server and the emulator's adbd. Orither
knows the phone by the relay's name, and pulling the cable cuts every connection in the middle of
whatever it carries, as a real one does.

    cable.py run --emulator 5580 --adb 5130 [--dir DIR] [--port 5672] [--name "Pixel 9"]
    cable.py in | out | stall [--dir DIR]     plugs in, pulls out, or leaves it in but dead
    cable.py out --after 20                   pulls out once 20 MB more have gone to the phone, as in the middle of an install
    cable.py out --at "--method link" --wait 0.3   pulls out 0.3 s after these words went either way, as in the middle of a command
    cable.py out --at "--method link" --lost  pulls out just before them: the phone never hears them
    cable.py check in | out [--dir DIR]       fails unless adb sees it so
    cable.py serial [--dir DIR]               what adb calls the phone on this cable

    ORITHER_TEST_USB=DIR/usb ANDROID_ADB_SERVER_PORT=5130 <Orither>

`in`, `out` and `check` ask adb's server from outside: whether it lists the phone, and whether a command
reaches it. Each says so on the screen and in DIR/log, and ends with 1 if it is not as it should be.

A second phone gets a cable of its own beside the first, in one list of USB devices:

    cable.py run --dir ONE --emulator 5580 --adb 5130 --beside emulator-5674
    cable.py run --dir TWO --emulator 5582 --adb 5130 --port 5674 --beside emulator-5672 --usb ONE/usb --socket 1-8

An emulator takes everything at once, so `run --speed 30` makes the cable as slow as a real one: about
30 MB/s for USB 2. Without it, no test hits the middle of an install.

The emulator has to talk to **another** adb server than Orither's (ORITHER_TESTBED_ADB_PORT for
android.sh), or it registers itself with Orither's behind the cable's back; `out` finds that too, since
any emulator Orither's server still lists counts. Use that other server for the test's own commands.
Nothing here touches USB, a real phone, or port 5037.
"""

import argparse
import asyncio
import json
import os
import shutil
import socket
import struct
import subprocess
import sys
import time
from pathlib import Path

HOME = Path(os.environ.get("ORITHER_TESTBED", Path.home() / ".cache/orither-testbed"))
SDK = Path(os.environ.get("ANDROID_HOME", Path.home() / "Android/Sdk"))
LOOK_EVERY = 0.2
"""How often the relay looks at what is wanted, and whether the phone offers debugging."""
SEEN_WITHIN = 8
"""How long adb may take to see a change."""


def say(dir, words):
    now = time.time()
    line = f"{time.strftime('%H:%M:%S', time.localtime(now))}.{int(now * 1000) % 1000:03d} {words}"
    print(line, flush=True)
    with open(dir / "log", "a") as log:
        log.write(line + "\n")


def ask(port, words):
    """Asks adb's server for something, and returns the answer, or None if it refused."""
    with socket.create_connection(("127.0.0.1", port), 2) as server:
        server.settimeout(2)
        server.sendall(b"%04x%s" % (len(words), words.encode()))
        if server.recv(4) != b"OKAY":
            return None
        size = server.recv(4)
        return server.recv(int(size, 16)).decode() if len(size) == 4 else ""


def listed(port):
    """What adb's server lists, by name. Empty if there is no server."""
    try:
        return dict(line.split("\t") for line in (ask(port, "host:devices") or "").splitlines())
    except OSError:
        return {}


def adbd_answers(port):
    """Whether the phone's adbd runs, which it does only with USB debugging on: it answers a greeting."""
    banner, connect = b"host::features=shell_v2", 0x4E584E43
    greeting = struct.pack("<6I", connect, 0x01000001, 0x100000, len(banner), sum(banner), connect ^ 0xFFFFFFFF)
    try:
        with socket.create_connection(("127.0.0.1", port), 1) as phone:
            phone.settimeout(1.5)
            phone.sendall(greeting + banner)
            return phone.recv(4) in (b"AUTH", b"CNXN", b"STLS")
    except OSError:
        return False


class Cable:
    def __init__(self, dir, emulator, adb, port, name, speed, usb, socket):
        self.usb, self.socket = usb, socket
        self.dir, self.adbd, self.adb, self.port, self.name = dir, emulator + 1, adb, port, name
        self.serial = f"emulator-{port}"
        self.now = "out"
        self.server = None
        self.ends = set()
        self.debugging = None
        self.speed = speed
        self.carried = 0
        self.cut_at = None
        self.words = None

    def wanted(self):
        """What is wanted now. A cut "after" some bytes is wanted once they have gone to the phone, and
        [`heard`] does one at some words."""
        try:
            wanted = (self.dir / "wanted").read_text()
            if wanted.startswith("{"):
                self.words = json.loads(wanted)
                return self.now
            self.words = None
            wanted, *after = wanted.split()
        except (FileNotFoundError, ValueError):
            return "out" if self.now == "out" else self.now
        if not after:
            self.cut_at = None
            return wanted
        if self.cut_at is None:
            self.cut_at = self.carried + float(after[0]) * 1e6
        return self.now if self.carried < self.cut_at else wanted

    async def run(self):
        self.show(None)
        while True:
            wanted = self.wanted()
            if wanted != self.now:
                await self.turn(wanted)
            if self.now != "out":
                await self.keep()
            await asyncio.sleep(LOOK_EVERY)

    async def heard(self, data):
        """Pulls the cable at the words it was to go at. Looked at by each piece, as adb sends a command in one."""
        words = self.words
        if not words or words["at"].encode() not in data:
            return
        self.words = None
        say(self.dir, f"heard {words['at']!r}")

        async def cut():
            await asyncio.sleep(words["wait"])
            (self.dir / "wanted").write_text("out")
            await self.turn("out")

        if words["lost"]:
            await cut()
        else:
            self.cutting = asyncio.create_task(cut())

    async def turn(self, wanted):
        if wanted == self.now:
            return
        if wanted == "out":
            if self.server:
                self.server.close()
                self.server = None
            cut = len(self.ends) // 2
            for end in list(self.ends):
                # Without a goodbye, as a pulled cable has none.
                end.get_extra_info("socket").setsockopt(socket.SOL_SOCKET, socket.SO_LINGER, struct.pack("ii", 1, 0))
                end.transport.abort()
            self.ends.clear()
            self.show(None)
            self.debugging = None
            say(self.dir, f"cable out, {cut} connections cut, {self.carried / 1e6:.1f} MB had gone to the phone")
            self.carried = 0
        else:
            if not self.server:
                self.server = await asyncio.start_server(self.carry, "127.0.0.1", self.port + 1)
            say(self.dir, "cable in" if wanted == "in" else "cable in, but nothing passes")
        self.now = wanted

    async def keep(self):
        """Shows the phone on USB as it is, and tells adb of it once it offers debugging."""
        if self.now == "stall":
            return
        known = await asyncio.to_thread(listed, self.adb)
        debugging = known.get(self.serial) in ("device", "unauthorized") or await asyncio.to_thread(adbd_answers, self.adbd)
        if debugging != self.debugging:
            self.debugging = debugging
            self.show(debugging)
            say(self.dir, f"USB debugging {'on' if debugging else 'off'}")
        if debugging and self.serial not in known:
            try:
                await asyncio.to_thread(ask, self.adb, f"host:emulator:{self.port + 1}")
            except OSError:
                pass

    async def carry(self, reader, writer):
        try:
            phone_reader, phone_writer = await asyncio.open_connection("127.0.0.1", self.adbd)
        except OSError:
            writer.transport.abort()
            return
        self.ends |= {writer, phone_writer}

        async def pipe(source, sink):
            try:
                while data := await source.read(65536):
                    while self.now == "stall":
                        await asyncio.sleep(LOOK_EVERY)
                    await self.heard(data)
                    sink.write(data)
                    await sink.drain()
                    if sink is phone_writer:
                        self.carried += len(data)
                        while self.cut_at is not None and self.carried >= self.cut_at:
                            await asyncio.sleep(LOOK_EVERY)
                    if self.speed:
                        await asyncio.sleep(len(data) / 1e6 / self.speed)
            except (OSError, RuntimeError):
                pass

        ways = [asyncio.create_task(pipe(reader, phone_writer)), asyncio.create_task(pipe(phone_reader, writer))]
        await asyncio.wait(ways, return_when=asyncio.FIRST_COMPLETED)
        for way in ways:
            way.cancel()
        for end in (writer, phone_writer):
            end.transport.abort()
            self.ends.discard(end)

    def show(self, debugging):
        """Writes Orither's list of USB devices: none, or a phone with its files, and adb's part if it offers that."""
        usb = self.usb
        usb.mkdir(parents=True, exist_ok=True)
        for old in [usb / self.socket, *usb.glob(f"{self.socket}:*")]:
            shutil.rmtree(old, ignore_errors=True)
        if debugging is None:
            return

        def put(name, files):
            new = self.dir / f"new-{name}"
            shutil.rmtree(new, ignore_errors=True)
            new.mkdir()
            for file, words in files.items():
                (new / file).write_text(words + "\n")
            new.rename(usb / name)

        put(f"{self.socket}:1.0", dict(bInterfaceClass="ff", bInterfaceSubClass="ff", bInterfaceProtocol="00", interface="MTP"))
        if debugging:
            put(f"{self.socket}:1.1", dict(bInterfaceClass="ff", bInterfaceSubClass="42", bInterfaceProtocol="01", interface="ADB Interface"))
        put(self.socket, dict(idVendor="18d1", idProduct="4ee7", manufacturer="Google", product=self.name, serial=self.serial))


def check(dir, wanted):
    """Whether adb sees the phone as it should, asked from outside, and says what it found."""
    about = json.loads((dir / "about.json").read_text())
    serial, port = about["serial"], about["adb"]
    deadline = time.time() + SEEN_WITHIN
    while True:
        known = listed(port)
        others = [name for name in known if name.startswith("emulator-") and name not in (serial, *about.get("beside", []))]
        right = known.get(serial) == "device" if wanted == "in" else serial not in known
        if (right and not others) or time.time() > deadline:
            break
        time.sleep(LOOK_EVERY)
    adb = [SDK / "platform-tools/adb", "-P", str(port), "-s", serial, "shell", "echo reached"]
    env = dict(os.environ, ANDROID_ADB_SERVER_PORT=str(port), ADB_USB="0", ADB_EMU="0", ADB_MDNS="0")
    try:
        done = subprocess.run(adb, env=env, capture_output=True, text=True, timeout=10, stdin=subprocess.DEVNULL)
        reached, words = "reached" in done.stdout, (done.stdout + done.stderr).strip()
    except subprocess.TimeoutExpired:
        reached, words = False, "no answer within 10 s"
    good = right and not others and reached == (wanted == "in")
    lists = ", ".join(f"{name} {state}" for name, state in known.items()) or "no phone"
    say(dir, f"check {wanted}: {'right' if good else 'WRONG'}. adb on {port} lists {lists}; a command said: {words}")
    return good


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("what", choices=["run", "in", "out", "stall", "check", "serial"])
    parser.add_argument("wanted", nargs="?", choices=["in", "out"])
    parser.add_argument("--dir", type=Path, default=HOME / "usb-cable")
    parser.add_argument("--emulator", type=int, default=5580, help="the emulator's console port")
    parser.add_argument("--adb", type=int, help="the port of the adb server Orither uses")
    parser.add_argument("--port", type=int, default=5672, help="an even port for the relay, which listens on the next one")
    parser.add_argument("--speed", type=float, default=0, help="MB/s of the cable, for run; 0 is as fast as it goes")
    parser.add_argument("--after", type=float, help="for out: only once this many MB more have gone to the phone")
    parser.add_argument("--at", help="for out: only once these words go to the phone or come from it")
    parser.add_argument("--wait", type=float, default=0, help="with --at: so many seconds later")
    parser.add_argument("--lost", action="store_true", help="with --at: before the words get through")
    parser.add_argument("--beside", action="append", default=[], help="for run: the name of a phone on another cable")
    parser.add_argument("--usb", type=Path, help="for run: the list of USB devices, if another cable has one")
    parser.add_argument("--socket", default="1-9", help="for run: where this cable is in that list")
    parser.add_argument("--name", default="sdk_gphone64_x86_64", help="what the phone calls itself on USB")
    args = parser.parse_args()
    dir = args.dir
    if args.what == "run":
        if args.adb in (None, 5037):
            parser.error("--adb: the port of the test's adb server, never 5037, which holds real phones")
        dir.mkdir(parents=True, exist_ok=True)
        (dir / "wanted").write_text("out")
        (dir / "about.json").write_text(json.dumps(dict(serial=f"emulator-{args.port}", adb=args.adb, beside=args.beside)))
        cable = Cable(dir, args.emulator, args.adb, args.port, args.name, args.speed, args.usb or dir / "usb", args.socket)
        try:
            asyncio.run(cable.run())
        except KeyboardInterrupt:
            pass
        finally:
            cable.show(None)
        return
    if args.what == "serial":
        print(json.loads((dir / "about.json").read_text())["serial"])
        return
    if args.what == "check":
        sys.exit(0 if check(dir, args.wanted or "in") else 1)
    if args.at:
        wanted = json.dumps(dict(at=args.at, wait=args.wait, lost=args.lost))
    else:
        wanted = args.what if args.after is None else f"{args.what} {args.after}"
    (dir / "wanted").write_text(wanted)
    if args.at or args.after is not None:
        # The rest happens in the middle of something, so there is nothing to check yet.
        return
    if args.what == "out":
        # The relay looks every so often: a cut that has not happened yet must not be checked.
        time.sleep(LOOK_EVERY * 2)
        sys.exit(0 if check(dir, "out") else 1)


if __name__ == "__main__":
    main()
