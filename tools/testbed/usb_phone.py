#!/usr/bin/env python3
"""A phone that is not there, to try setup over a USB cable without one.

It is a folder like Linux's list of USB devices, and an adb server of its own that answers like the
phone's maker does, refusals included. The real adb talks to it, so what Orither reads is adb's own
output. Nothing here touches USB, a real phone, or port 5037.

    usb_phone.py run [--dir DIR] [--port 5130]    plays the phone until stopped
    usb_phone.py do <words> ...                   does something to it, and prints how it is now

    ORITHER_TEST_USB=DIR/usb ANDROID_ADB_SERVER_PORT=5130 <Orither>

What a person or a cable does:
    plug <phone>            one of the names in PHONES below; unplug
    debugging on|off        the switch in Developer options
    allow | deny            the answer to "Allow USB debugging?"
    install yes|no          the answer to the phone's own question about an install, where it has one
    set <what> on|off       install-via-usb, security-settings (Xiaomi), monitoring (OPPO and others),
                            question (whether installs ask at all), locked, held (another program has
                            the phone), udev (a computer that may use it), app-ops (whether the shell
                            may set the maker's own)
    app <version>|none      what is installed already
    restart                 the phone restarts
    state | log             how it is; every command it was asked, one a line
"""

import argparse
import asyncio
import json
import os
import re
import shutil
import struct
import sys
import time
from pathlib import Path

HOME = Path(os.environ.get("ORITHER_TESTBED", Path.home() / ".cache/orither-testbed")) / "usb-phone"
PACKAGE = "dev.orither"
# adb's own version of its protocol, which has been 41 since platform-tools 28: a client of another one
# stops the server (packages/modules/adb/adb.h, ADB_SERVER_VERSION).
PROTOCOL = 41

# What each phone says of itself on USB and in its properties. The numbers are from libmtp's list
# (music-players.h); the names a phone gives itself on USB differ by model, so both kinds are here.
PHONES = {
    "poco": dict(maker="Xiaomi", product="POCO F7", vendor="2717", brand="POCO", model="25053PC47G", market="POCO F7", sdk=36),
    # Many Xiaomis say their chip's name instead of their own.
    "redmi": dict(maker="Xiaomi", product="SM6225-MTP _SN:5D2F0C11", vendor="2717", brand="Redmi", model="23053RN02Y", market="Redmi 12", sdk=33),
    "galaxy": dict(maker="SAMSUNG", product="SAMSUNG_Android", vendor="04e8", brand="samsung", model="SM-A546B", market="", sdk=36),
    "pixel": dict(maker="Google", product="Pixel 8", vendor="18d1", brand="google", model="Pixel 8", market="", sdk=37),
    "oneplus": dict(maker="OnePlus", product="OnePlus 12", vendor="2a70", brand="OnePlus", model="CPH2581", market="OnePlus 12", sdk=36),
    "oppo": dict(maker="OPPO", product="OPPO Reno12", vendor="22d9", brand="OPPO", model="CPH2625", market="OPPO Reno12 5G", sdk=35),
    "realme": dict(maker="realme", product="realme GT 6", vendor="22d9", brand="realme", model="RMX3851", market="realme GT 6", sdk=35),
    "vivo": dict(maker="vivo", product="vivo", vendor="2d95", brand="vivo", model="V2318", market="V30", sdk=35),
    "honor": dict(maker="HONOR", product="HONOR 200", vendor="339b", brand="HONOR", model="ELI-NX9", market="HONOR 200", sdk=35),
    "huawei": dict(maker="HUAWEI", product="HUAWEI P30", vendor="12d1", brand="HUAWEI", model="ELE-L29", market="HUAWEI P30", sdk=29),
    "motorola": dict(maker="motorola", product="motorola edge 50", vendor="22b8", brand="motorola", model="motorola edge 50", market="", sdk=35),
    "other": dict(maker="Fairphone", product="FP5", vendor="2ae5", brand="Fairphone", model="FP5", market="", sdk=34),
}

# --- Refusals, as reported word for word. A line marked "seen in a search excerpt" was not read on its own page. ---

# The report behind desktop/src-tauri/src/features/setup.rs' XIAOMI_REFUSAL: a Xiaomi phone, Orither 0.3.0.
INSTALL_GRANT = (
    "Exception occurred while executing 'install': java.lang.SecurityException: You need the "
    "android.permission.INSTALL_GRANT_RUNTIME_PERMISSIONS permission to use the "
    "PackageManager.INSTALL_GRANT_ALL_REQUESTED_PERMISSIONS flag\n"
    "\tat com.android.server.pm.PackageInstallerService.createSessionInternal(PackageInstallerService.java:973)\n"
)
# Redmi 9 Power, Android 12: https://github.com/Genymobile/gnirehtet/issues/514
INSTALL_RESTRICTED = "Failure [INSTALL_FAILED_USER_RESTRICTED: Install canceled by user]\n"
# Mi Max 2 and a phone with HyperOS 2, both seen in a search excerpt:
# https://forum.xda-developers.com/apps/betterbatterystats/unable-to-grant-permissions-using-adb-t3812658
GRANT = (
    "\nException occurred while executing 'grant':\njava.lang.SecurityException: grantRuntimePermission: Neither user 2000 "
    "nor current process has android.permission.GRANT_RUNTIME_PERMISSIONS.\n"
)
# Redmi Note 7, Android 9:
# https://discuss.appium.io/t/permission-denial-writing-to-settings-requires-android-permission-write-secure-settings-on-xiaomi-device/32095
SETTINGS = "Security exception: Permission denial: writing to settings requires:android.permission.WRITE_SECURE_SETTINGS\n"
# No report found of what a Xiaomi says to an app-op it does not let the shell set. This is Android's
# own answer to a caller without the permission (AppOpsService.setMode), so only its kind is likely.
APP_OPS = "java.lang.SecurityException: uid 2000 does not have android.permission.MANAGE_APP_OPS_MODES.\n"
# Android's own answer to an app-op it does not know (AppOpsService.verifyIncomingOp).
BAD_OP = "java.lang.IllegalArgumentException: Bad operation #{}\n"

# Android's own answer to an app-op that its version does not have yet (AppOpsShellCommand).
UNKNOWN_OP = "Error: Unknown operation string: {}\n"
NEWER_OPS = {"ACCESS_RESTRICTED_SETTINGS": 33, "MANAGE_EXTERNAL_STORAGE": 30}

RUNTIME = [
    "POST_NOTIFICATIONS", "CAMERA", "RECORD_AUDIO", "READ_CONTACTS", "READ_MEDIA_IMAGES", "READ_MEDIA_VIDEO", "BLUETOOTH_CONNECT",
    "READ_PHONE_STATE", "READ_CALL_LOG", "ANSWER_PHONE_CALLS", "CALL_PHONE",
]


LISTENER = "dev.orither/dev.orither.feature.whatsapp.WhatsAppListener"
CONTROL = "dev.orither/dev.orither.feature.control.ControlService"
OPS = {"MANAGE_EXTERNAL_STORAGE": "all-files", "PROJECT_MEDIA": "project-media", "10008": "autostart", "10021": "background-windows"}


def permissions(*names):
    return [f"permission:android.permission.{name}" for name in names]


# What each thing on the phone needs, as Working.kt has it. The helper never runs on a stand-in.
CALLS = permissions("READ_PHONE_STATE", "READ_CALL_LOG", "ANSWER_PHONE_CALLS", "CALL_PHONE", "READ_CONTACTS")
STORAGE = permissions("READ_EXTERNAL_STORAGE", "WRITE_EXTERNAL_STORAGE")
NEEDS = {
    "notifications": lambda sdk: ["notification-access"],
    "whatsapp": lambda sdk: ["notification-access"],
    "calls": lambda sdk: CALLS,
    "contacts": lambda sdk: permissions("READ_CONTACTS"),
    "photos": lambda sdk: permissions("READ_MEDIA_IMAGES", "READ_MEDIA_VIDEO") if sdk >= 33 else STORAGE[:1],
    "files": lambda sdk: ["all-files"] if sdk >= 30 else STORAGE,
    "speaker": lambda sdk: [],
    "background": lambda sdk: ["battery", "autostart"],
    "restarts": lambda sdk: ["autostart"],
    **{thing: lambda sdk: ["extended"] for thing in
       ("messages", "apps", "app-windows", "screen", "touch", "typing", "clipboard", "microphone", "camera", "handoff")},
}


class Phone:
    """How the phone is, and what it answers in adb's shell."""

    def __init__(self, folder):
        self.tree = folder / "usb"
        self.changed = asyncio.Event()
        self.become(None)

    def become(self, kind):
        """A phone of this kind, as it comes out of its box."""
        self.kind = kind
        self.plugged = self.debugging = self.allowed = False
        self.asking = False
        self.switches = {
            "install-via-usb": True, "security-settings": True, "monitoring": False, "question": False,
            "locked": False, "held": False, "udev": True, "app-ops": True,
        }
        self.answer = None
        self.app = None
        self.edition = "full"
        self.granted, self.ops, self.settings, self.idle = set(), {}, {}, set()
        self.listeners = set()
        self.turned_off = set()
        self.log = []
        self.starting = 0

    @property
    def about(self):
        return PHONES[self.kind or "other"]

    @property
    def serial(self):
        return {"poco": "8f1c2d3e", "redmi": "5d2f0c11"}.get(self.kind, f"{self.kind}0001")

    @property
    def xiaomi(self):
        return self.about["maker"] == "Xiaomi"

    @property
    def trusted(self):
        """Whether this phone lets its shell hand out permissions."""
        if self.xiaomi:
            return self.switches["security-settings"]
        return not self.switches["monitoring"]

    def draw(self):
        """Writes the phone into the folder Orither reads, as Linux describes one."""
        shutil.rmtree(self.tree, ignore_errors=True)
        self.tree.mkdir(parents=True)
        if not self.plugged or self.starting > time.monotonic():
            return
        parts = [dict(bInterfaceClass="ff", bInterfaceSubClass="ff", bInterfaceProtocol="00", interface="MTP")]
        if self.debugging:
            parts.append(dict(bInterfaceClass="ff", bInterfaceSubClass="42", bInterfaceProtocol="01", interface="ADB Interface"))
        for at, part in enumerate(parts):
            self.write(f"1-9:1.{at}", part)
        # Last, as a device without its parts would be taken for something else.
        self.write("1-9", dict(idProduct="ff48", manufacturer=self.about["maker"], product=self.about["product"],
                               serial=self.serial, idVendor=self.about["vendor"]))

    def write(self, name, files):
        folder = self.tree / name
        folder.mkdir()
        for file, text in files.items():
            (folder / file).write_text(text + "\n")

    def listed(self):
        """What adb says of it: its state, or None while adb does not see it."""
        if not self.plugged or not self.debugging or self.switches["held"] or self.starting > time.monotonic():
            return None
        if not self.switches["udev"]:
            return "no permissions (missing udev rules? user is in the plugdev group)"
        return "device" if self.allowed else "unauthorized"

    def line(self, long):
        state = self.listed()
        if state is None:
            return ""
        if not long:
            return f"{self.serial}\t{state}\n"
        about = ""
        if state == "device":
            model = re.sub(r"[^A-Za-z0-9_]", "_", self.about["model"])
            about = f" product:{self.kind} model:{model} device:{self.kind}"
        return f"{self.serial:<22} {state} usb:1-9{about} transport_id:1\n"

    def state(self):
        return dict(
            phone=self.kind, plugged=self.plugged, debugging=self.debugging, adb=self.listed(), asks=self.asking,
            app=self.app, granted=sorted(self.granted), ops=self.ops, settings=self.settings, battery=sorted(self.idle),
            listeners=sorted(self.listeners), switches=self.switches,
        )

    # --- adb's shell ---

    def shell(self, line):
        """What the phone answers to one command: its output, its errors and its exit code."""
        self.log.append(line)
        words = [word.strip("'\"") for word in line.replace(";", " ; ").split()]
        out, err, code = "", "", 0
        while words:
            end = words.index(";") if ";" in words else len(words)
            one, words = words[:end], words[end + 1:]
            if one:
                said, failed, code = self.command(one)
                out, err = out + said, err + failed
        return out, err, code

    def command(self, words):
        match words:
            case ["getprop"]:
                return "".join(f"[{name}]: [{value}]\n" for name, value in self.properties().items() if value), "", 0
            case ["getprop", name]:
                return self.properties().get(name, "") + "\n", "", 0
            case ["echo", *rest]:
                return " ".join(rest) + "\n", "", 0
            case ["pm", "path", str(package)] if package == PACKAGE:
                return (f"package:/data/app/~~stand==/{PACKAGE}-in==/base.apk\n", "", 0) if self.app else ("", "", 1)
            case ["dumpsys", "package", str(package)] if package == PACKAGE:
                return self.package(), "", 0
            case ["pm", "grant", _, permission]:
                return self.grant(permission.removeprefix("android.permission."))
            case ["cmd", "deviceidle", "whitelist", *change] | ["dumpsys", "deviceidle", "whitelist", *change]:
                for one in change:
                    self.idle.add(one.lstrip("+"))
                listed = "".join(f"user,{one},10234\n" for one in sorted(self.idle))
                return (f"Added: {PACKAGE}\n" if change else listed), "", 0
            case ["cmd", "notification", "allow_listener", listener]:
                self.listeners.add(listener)
                self.settings["enabled_notification_listeners"] = ":".join(sorted(self.listeners))
                return "", "", 0
            case ["appops", "set", *rest]:
                return self.app_op([word for word in rest if word != "--uid"])
            case ["appops", "get", _, op]:
                mode = self.ops.get(op)
                return (f"{op}: {mode}\n" if mode else "No operations.\nDefault mode: default\n"), "", 0
            case ["settings", "get", _, name]:
                return self.settings.get(name, "null") + "\n", "", 0
            case ["settings", "put", _, name, *value]:
                if not self.trusted:
                    return "", SETTINGS, 255
                self.settings[name] = " ".join(value)
                return "", "", 0
            case ["am", "start", *_]:
                return "Starting: Intent { cmp=dev.orither/.MainActivity }\n", "", 0
            case ["dumpsys", "window", *_] | ["dumpsys", "trust", *_]:
                asker = "com.miui.securitycenter/com.miui.permcenter.install.AdbInstallActivity"
                front = asker if self.answer and self.xiaomi else "com.android.launcher3/com.android.launcher3.Launcher"
                return f"deviceLocked={int(self.switches['locked'])}\n  mCurrentFocus=Window{{1a2b3c u0 {front}}}\n", "", 0
            case ["content", "call", *rest]:
                return self.provider(rest)
        return "", f"/system/bin/sh: {words[0]}: inaccessible or not found\n", 127

    def properties(self):
        about = self.about
        return {
            "ro.product.manufacturer": about["maker"], "ro.product.brand": about["brand"], "ro.product.model": about["model"],
            "ro.build.version.sdk": str(about["sdk"]), "persist.sys.locale": "en-GB", "ro.product.cpu.abi": "arm64-v8a",
            "ro.product.marketname": about["market"] if self.xiaomi else "",
            "ro.config.marketing_name": about["market"] if self.kind in ("honor", "huawei") else "",
            "ro.vendor.oplus.market.name": about["market"] if self.kind in ("oneplus", "oppo", "realme") else "",
            "persist.security.adbinput": str(int(self.switches["security-settings"])) if self.xiaomi else "",
            "persist.security.adbinstall": str(int(self.switches["install-via-usb"])) if self.xiaomi else "",
            "sys.user.0.ce_available": "true",
        }

    def package(self):
        if not self.app:
            return f"Unable to find package: {PACKAGE}\n"
        lines = [f"  Package [{PACKAGE}] (1a2b3c):", f"    versionName={self.app}", "    runtime permissions:"]
        if self.edition == "full":
            lines[:0] = [f"        4d5e6f {LISTENER} filter 7a8b9c", "  [dev.orither.cable]:"]
        names = [*RUNTIME, "WRITE_SECURE_SETTINGS"]
        return "\n".join(lines + [f"      android.permission.{name}: granted={str(name in self.granted).lower()}" for name in names]) + "\n"

    def grant(self, name):
        if not self.app:
            return "", f"\nException occurred while executing 'grant':\njava.lang.IllegalArgumentException: Unknown package: {PACKAGE}\n", 255
        if not self.trusted:
            return "", GRANT, 255
        self.granted.add(name)
        return "", "", 0

    def app_op(self, words):
        _, op, mode = words
        if self.about["sdk"] < NEWER_OPS.get(op, 0):
            return "", UNKNOWN_OP.format(op), 255
        if op.isdigit() and int(op) >= 10000 and not self.xiaomi:
            return "", BAD_OP.format(op), 255
        if not self.trusted or (op.isdigit() and not self.switches["app-ops"]):
            return "", APP_OPS, 255
        self.ops[op] = mode
        return "", "", 0

    def provider(self, words):
        """The app's own provider for setup, which exits with 0 whatever it says. This one links nobody."""
        after = lambda flag: words[words.index(flag) + 1] if flag in words else ""
        if not self.app:
            return "", "Error while accessing provider:dev.orither.cable\njava.lang.IllegalStateException: Could not find provider: dev.orither.cable\n", 0
        match after("--method"):
            case "access":
                said = "answer=" + json.dumps(self.access())
            case "turn-off":
                asked = set(after("--arg").split(","))
                unknown = asked - set(NEEDS)
                said = f"error=nothing on the phone is called {min(unknown)}" if unknown else "answer=" + ",".join(sorted(asked - self.turned_off))
                self.turned_off |= set() if unknown else asked
            case "link":
                said = "error=locked" if self.switches["locked"] else "error=the stand-in links nobody"
            case method:
                said = f"error=no method {method}"
        return f"Result: Bundle[{{{said}}}]\n", "", 0

    def holds(self):
        """The ids of the needs that are met."""
        met = {f"permission:android.permission.{name}" for name in self.granted}
        met |= {need for op, need in OPS.items() if self.ops.get(op) == "allow"}
        if CONTROL in self.settings.get("enabled_accessibility_services", "") and self.settings.get("accessibility_enabled") == "1":
            met.add("accessibility")
        if LISTENER in self.listeners:
            met.add("notification-access")
        if PACKAGE in self.idle:
            met.add("battery")
        return met

    def access(self):
        met, sdk, items = self.holds(), self.about["sdk"], []
        for thing, needs in NEEDS.items():
            missing = [need for need in needs(sdk) if need not in met and (need != "autostart" or self.xiaomi)]
            if thing in self.turned_off:
                missing = ["turned-off"]
            items.append(dict(id=thing, state="off" if missing else "ready", by=None if missing else "app", missing=missing, limits=[]))
        return dict(items=items, engine=False, granted=sorted(met))

    async def install(self, words, read, size):
        """Takes an APK as `cmd package install` does, and answers as this phone would."""
        self.log.append(" ".join(words))
        while size > 0:
            size -= len(await read(min(size, 1 << 16)))
        if self.xiaomi and "-g" in words and not self.trusted:
            return INSTALL_GRANT
        if self.xiaomi and not self.switches["install-via-usb"]:
            return INSTALL_RESTRICTED
        if self.switches["question"]:
            self.answer = answer = asyncio.get_running_loop().create_future()
            self.changed.set()
            # MIUI's question answers itself with no after ten seconds.
            try:
                said = await asyncio.wait_for(answer, 10)
            except TimeoutError:
                said = False
            if self.answer is answer:
                self.answer = None
            if not said:
                return INSTALL_RESTRICTED
        self.app = os.environ.get("ORITHER_TEST_APP", "0.6.5")
        if "-g" in words:
            self.granted |= set(RUNTIME)
        return "Success\n"

    # --- what a person or a cable does ---

    async def do(self, words):
        match words:
            case ["plug", kind] if kind in PHONES:
                if kind != self.kind:
                    self.become(kind)
                self.plugged = True
            case ["unplug"]:
                self.plugged = self.asking = False
                if self.answer and not self.answer.done():
                    self.answer.set_result(False)
                self.answer = None
            case ["debugging", ("on" | "off") as on]:
                self.debugging, self.asking = on == "on", on == "on" and not self.allowed
            case ["allow"]:
                self.allowed, self.asking = True, False
            case ["deny"]:
                self.asking = False
            case ["install", ("yes" | "no") as said]:
                if self.answer is None:
                    return "the phone is asking nothing"
                self.answer.set_result(said == "yes")
            case ["set", name, ("on" | "off") as on] if name in self.switches:
                self.switches[name] = on == "on"
            case ["app", version]:
                self.app = None if version == "none" else version
            case ["restart"]:
                self.starting = time.monotonic() + 6
                self.draw()
                self.changed.set()
                asyncio.get_running_loop().call_later(6.1, lambda: (self.draw(), self.changed.set()))
            case ["log"]:
                return "\n".join(self.log)
            case ["state"]:
                pass
            case _:
                return f"it cannot {' '.join(words)}"
        self.draw()
        self.changed.set()
        return json.dumps(self.state())


class Adb:
    """An adb server with only this phone, as far as the adb command asks one (docs/dev/services.md)."""

    def __init__(self, phone):
        self.phone = phone
        self.forwards = {}
        self.watchers = set()

    async def serve(self, reader, writer):
        try:
            await self.requests(reader, writer)
        except (asyncio.IncompleteReadError, ConnectionError):
            pass
        finally:
            writer.close()

    async def requests(self, reader, writer):
        chosen = False
        while True:
            request = (await reader.readexactly(int(await reader.readexactly(4), 16))).decode()
            if chosen and not request.startswith("host"):
                return await self.service(request, reader, writer)
            name = re.sub(r"^host(-serial:[^:]+|-usb|-local)?:", "", request)
            if name == "version":
                return self.okay(writer, f"{PROTOCOL:04x}")
            if name == "kill":
                self.forwards.clear()
                return writer.write(b"OKAY")
            if name in ("devices", "devices-l"):
                return self.okay(writer, self.phone.line(name.endswith("-l")))
            if name in ("track-devices", "track-devices-l"):
                return await self.track(writer, name.endswith("-l"))
            if name in ("features", "host-features"):
                return self.okay(writer, "shell_v2,cmd,stat_v2,fixed_push_mkdir")
            if name in ("reconnect", "reconnect-offline"):
                # adb drops the phone and takes it up again, and an unanswered phone asks once more.
                self.phone.asking = self.phone.debugging and not self.phone.allowed
                return self.okay(writer, "reconnecting 8f1c2d3e [unauthorized]\n")
            if self.phone.listed() != "device":
                return self.fail(writer, self.missing())
            if name == "get-state":
                return self.okay(writer, "device")
            if name.startswith(("tport:", "transport:", "transport-")):
                writer.write(b"OKAY" + (struct.pack("<Q", 1) if name.startswith("tport:") else b""))
                chosen = True
                continue
            if name.startswith("forward:"):
                return await self.forward(name.split(":", 1)[1].removeprefix("norebind:"), writer)
            if name == "list-forward":
                return self.okay(writer, "".join(f"{self.phone.serial} tcp:{port} {remote}\n" for port, (_, remote) in self.forwards.items()))
            if name.startswith("killforward:"):
                server, _ = self.forwards.pop(name.rsplit(":", 1)[1], (None, None))
                if server:
                    server.close()
                return writer.write(b"OKAYOKAY")
            return self.fail(writer, f"unknown host service '{request}'")

    def missing(self):
        state = self.phone.listed()
        if state == "unauthorized":
            return ("device unauthorized.\nThis adb server's $ADB_VENDOR_KEYS is not set\nTry 'adb kill-server' if that seems wrong.\n"
                    "Otherwise check for a confirmation dialog on your device.")
        return f"device '{self.phone.serial}' not found" if state is None else state

    def okay(self, writer, text):
        writer.write(b"OKAY" + f"{len(text.encode()):04x}{text}".encode())

    def fail(self, writer, text):
        writer.write(b"FAIL" + f"{len(text.encode()):04x}{text}".encode())

    async def track(self, writer, long):
        writer.write(b"OKAY")
        told = None
        wake = asyncio.Event()
        self.watchers.add(wake)
        try:
            while not writer.is_closing():
                now = self.phone.line(long)
                if now != told:
                    told = now
                    writer.write(f"{len(now.encode()):04x}{now}".encode())
                    await writer.drain()
                wake.clear()
                await wake.wait()
        finally:
            self.watchers.discard(wake)

    async def forward(self, spec, writer):
        local, remote = spec.split(";")

        async def carry(reader, back):
            target = os.environ.get("ORITHER_TEST_PHONE_PORT") if remote == "tcp:47184" else None
            if not target or self.phone.listed() != "device":
                return back.close()
            try:
                far_reader, far = await asyncio.open_connection("127.0.0.1", int(target))
            except OSError:
                return back.close()
            await asyncio.gather(self.pump(reader, far), self.pump(far_reader, back))

        server = await asyncio.start_server(carry, "127.0.0.1", int(local.split(":")[1]))
        port = str(server.sockets[0].getsockname()[1])
        self.forwards[port] = server, remote
        writer.write(b"OKAY" + b"OKAY" + f"{len(port):04x}{port}".encode())

    async def pump(self, reader, writer):
        try:
            while data := await reader.read(1 << 16):
                writer.write(data)
                await writer.drain()
        except ConnectionError:
            pass
        writer.close()

    async def service(self, request, reader, writer):
        kind, _, command = request.partition(":")
        if kind == "exec" and "package" in command and "install" in command:
            writer.write(b"OKAY")
            words = [word.strip("'") for word in command.split()]
            size = int(words[words.index("-S") + 1]) if "-S" in words else 0
            return writer.write((await self.phone.install(words, reader.readexactly, size)).encode())
        if kind.startswith("shell"):
            writer.write(b"OKAY")
            if not command:
                command = await self.typed(reader, "v2" in kind)
            out, err, code = self.phone.shell(command)
            if "v2" not in kind:
                return writer.write((out + err).encode())
            for at, text in ((1, out), (2, err)):
                if text:
                    writer.write(struct.pack("<BI", at, len(text.encode())) + text.encode())
            return writer.write(struct.pack("<BIB", 3, 1, code))
        self.fail(writer, f"no service {request}")

    async def typed(self, reader, framed):
        """What is typed into a shell opened without a command, until its end (kIdStdin and kIdCloseStdin in shell_protocol.h)."""
        text = b""
        while framed:
            at, size = struct.unpack("<BI", await reader.readexactly(5))
            data = await reader.readexactly(size)
            if at == 0:
                text += data
            elif at == 4:
                break
        return "; ".join(line for line in text.decode().splitlines() if line.strip() and line.strip() != "exit")


async def run(folder, port):
    if port == 5037:
        sys.exit("port 5037 is the real adb server, which holds real phones: pick another")
    folder.mkdir(parents=True, exist_ok=True)
    phone = Phone(folder)
    phone.draw()
    adb = Adb(phone)

    async def told(reader, writer):
        said = await phone.do((await reader.readline()).decode().split())
        writer.write((said + "\n").encode())
        await writer.drain()
        writer.close()

    async def tell():
        while True:
            await phone.changed.wait()
            phone.changed.clear()
            for wake in list(adb.watchers):
                wake.set()

    control = folder / "control"
    control.unlink(missing_ok=True)
    server = await asyncio.start_server(adb.serve, "127.0.0.1", port)
    await asyncio.start_unix_server(told, control)
    print(f"ORITHER_TEST_USB={folder / 'usb'} ANDROID_ADB_SERVER_PORT={port}", flush=True)
    await asyncio.gather(server.serve_forever(), tell())


async def do(folder, words):
    reader, writer = await asyncio.open_unix_connection(folder / "control")
    writer.write((" ".join(words) + "\n").encode())
    print((await reader.read()).decode().strip())
    writer.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--dir", type=Path, default=HOME)
    commands = parser.add_subparsers(dest="command", required=True)
    running = commands.add_parser("run")
    running.add_argument("--port", type=int, default=5130)
    commands.add_parser("do").add_argument("words", nargs="+")
    args = parser.parse_args()
    try:
        asyncio.run(run(args.dir, args.port) if args.command == "run" else do(args.dir, args.words))
    except KeyboardInterrupt:
        pass


if __name__ == "__main__":
    main()
