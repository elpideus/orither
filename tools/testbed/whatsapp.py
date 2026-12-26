#!/usr/bin/env python3
"""Tells a test copy of Orither that has WhatsApp's guard on what to do (desktop.sh, ORITHER_TESTBED_WHATSAPP;
desktop/src-tauri/src/features/whatsapp/native/tries.rs). Debug builds only. It prints one JSON object.

  whatsapp.py link                      asks for a code to scan
  whatsapp.py code                      shows it in this terminal, each new one in turn, until the phone linked
  whatsapp.py status                    where it is, and how many chats the guard allows
  whatsapp.py find <name>               the ids of the one chat or person with exactly this name, or how many there are;
                                        of a group also how many people are in it, and how many of them are others
  whatsapp.py prove                     asks for two things the guard must refuse, which nobody would notice
  whatsapp.py say <chat> <text> [--answer <id>]
  whatsapp.py picture|video|file <chat> <path> <text> [--answer <id>]
  whatsapp.py album <chat> <path> <text> <path> <text> …
  whatsapp.py sticker|voice <chat> <path> [--answer <id>]     any picture, any sound
  whatsapp.py react <chat> <id> <emoji>                       "" takes it back
  whatsapp.py edit <chat> <id> <text>
  whatsapp.py delete <chat> <id> [--for-me]
  whatsapp.py last <chat> [count]       its newest messages: kind and state, no words
  whatsapp.py state <chat> <id>
  whatsapp.py show <chat> <file.png>    opens it in the window, and takes a picture of that conversation, not of the list
  whatsapp.py shapes                    counts of everything there is, and nothing that tells whose
  whatsapp.py fetch <kind> [count [days]]  fetches some files not here yet, of the last days: image, video, voice, …, or people
  whatsapp.py left                      what the helper sent and what it refused, counted, and what of it was wrong
  whatsapp.py unlink                    takes this copy off the phone's list, and deletes what it kept

ORITHER_TESTBED names the state folder, as for desktop.sh. Every text begins with ORITHER_TESTBED_WHATSAPP_WHO, which
says who is writing; without it nothing is sent. A sticker or voice message cannot say so, and goes only to a group, right
after a text. Nothing leaves within 8 seconds of the last, nor more than 60 times in 24 hours. A person, as against a
group, gets 10 at most in all, between 10:00 and 20:00, and none once they answered.
"""
import base64
import collections
import json
import os
import re
import socket
import subprocess
import sys
import tempfile
import time

STATE = os.path.join(os.environ.get("ORITHER_TESTBED") or os.path.expanduser("~/.cache/orither-testbed"), "desktop")
PROFILE = os.path.join(STATE, "profile")
SOCKET = os.path.join(PROFILE, "runtime/orither/whatsapp.sock")
KEPT = os.path.join(PROFILE, "data/dev.orither.desktop/whatsapp-client")
DISPLAY = ":" + os.environ.get("ORITHER_TESTBED_DISPLAY", "96")
# Where the conversation is in the window of a new profile, right of the list of chats.
CONVERSATION = "700x820+540+0"
# When each thing left, and whether to a person. Beside the profile, so that a new one does not start the day anew.
JOURNAL = os.path.join(STATE, "whatsapp-sent.log")
A_DAY, APART, THUMB = 60, 8, 96
A_PERSON, FROM, UNTIL = 10, 10, 20
# What the library tells others by itself, as the helper's log names it (`told` in helpers/whatsapp/src/guard.rs).
BY_ITSELF = {
    "receipt inactive -": "a message of theirs reached this computer",
    "receipt status -": "a status post of theirs reached this computer",
    "receipt retry -": "a message of theirs is wanted again",
}


def stop(why):
    sys.exit(f"whatsapp.py: {why}")


def ask(order, /, **arguments):
    line = json.dumps({"id": 1, "op": "tool", "name": order, "arguments": arguments, "client": "whatsapp.py"})
    with socket.socket(socket.AF_UNIX) as s:
        try:
            s.connect(SOCKET)
        except OSError as err:
            stop(f"no copy for tries listens at {SOCKET} ({err.strerror})")
        s.sendall(line.encode() + b"\n")
        answer = s.makefile().readline()
    answer = json.loads(answer or '{"error": "Orither went away"}')
    if "error" in answer:
        stop(answer["error"])
    return answer["ok"]["content"][0]


def run(*command, given=None):
    done = subprocess.run(command, input=given, capture_output=True)
    if done.returncode:
        stop(f"{command[0]}: {done.stderr.decode(errors='replace').strip()[-300:]}")
    return done.stdout


def ffmpeg(*arguments):
    return run("ffmpeg", "-nostdin", "-v", "error", *arguments)


def said(text):
    who = os.environ.get("ORITHER_TESTBED_WHATSAPP_WHO", "").strip()
    if not who:
        stop("ORITHER_TESTBED_WHATSAPP_WHO must say who is writing")
    return f"{who} {text.strip()}"


def measured(path):
    """What the window works out of a picture or a video before it sends it."""
    size = json.loads(run("ffprobe", "-v", "error", "-select_streams", "v:0", "-show_entries",
                          "stream=width,height:format=duration", "-of", "json", path))
    if not size.get("streams"):
        stop(f"{path} is no picture or video")
    side = f"scale='min({THUMB},iw)':'min({THUMB},ih)':force_original_aspect_ratio=decrease"
    thumb = ffmpeg("-i", path, "-frames:v", "1", "-vf", side, "-f", "mjpeg", "-")
    told = {"width": size["streams"][0]["width"], "height": size["streams"][0]["height"], "thumb": base64.b64encode(thumb).decode()}
    seconds = round(float(size.get("format", {}).get("duration") or 0))
    return told | ({"seconds": seconds} if seconds else {})


def leaving(chat, count=1):
    """Waits until something may leave for this chat, slowly enough for one person, and writes it down; or stops."""
    newest = ask("last", chat=chat, count=50)["messages"]  # which stops here if the guard does not allow the chat
    try:
        with open(JOURNAL) as journal:
            sent = [(float(at), whom) for at, whom in map(str.split, journal)]
    except OSError:
        sent = []
    group, now = chat.endswith("@g.us"), time.time()
    today = [at for at, _ in sent if at > now - 86_400]
    if len(today) + count > A_DAY:
        stop(f"{len(today)} left in the last 24 hours, and {A_DAY} are the most: WhatsApp blocks accounts that send like a machine")
    if not group:
        theirs = [at for at, whom in sent if whom == "person"]
        if len(theirs) + count > A_PERSON:
            stop(f"{len(theirs)} left for a person already, and {A_PERSON} are the most in all")
        if not FROM <= time.localtime().tm_hour < UNTIL:
            stop(f"a person gets something only between {FROM}:00 and {UNTIL}:00")
        if theirs and any(not one["mine"] and one["at"] / 1000 > theirs[0] for one in newest):
            stop("they answered: nothing more goes to them")
    if sent:
        time.sleep(min(APART, max(0, APART - (now - sent[-1][0]))))
    with open(os.open(JOURNAL, os.O_WRONLY | os.O_CREAT | os.O_APPEND, 0o600), "w") as journal:
        journal.write(f"{time.time()} {'group' if group else 'person'}\n" * count)
    return {"left_in_24_hours": len(today) + count}


def send(chat, count, answer, **what):
    counted = leaving(chat, count)
    return ask("send", chat=chat, quote=answer, **what) | counted


def after_a_text(chat, what):
    """A sticker or a voice message does not say who writes, so the text before it has to."""
    if not chat.endswith("@g.us"):
        stop(f"a {what} goes only to a group, as it cannot say who writes")
    before = ask("last", chat=chat, count=1)["messages"]
    if not before or not before[0]["mine"] or before[0]["kind"] != "text":
        stop(f"a {what} goes right after a text that says who writes: whatsapp.py say …")


def files(chat, kind, given, answer):
    """Files with their captions: (path, text) pairs. A sticker or a voice message has none."""
    with tempfile.TemporaryDirectory(prefix="orither-tries-") as folder:
        ready = []
        for n, (path, text) in enumerate(given):
            path = os.path.abspath(path)
            if not os.path.isfile(path):
                stop(f"{path} is no file")
            file = {"path": path}
            if kind == "voice":
                file = {"path": os.path.join(folder, f"{n}.raw"), "as": "voice"}
                ffmpeg("-i", path, "-f", "s16le", "-ac", "1", "-ar", "48000", file["path"])
            elif kind == "sticker":
                file = {"path": os.path.join(folder, f"{n}.webp"), "as": "sticker", "width": 512, "height": 512}
                square = "scale=512:512:force_original_aspect_ratio=decrease,format=rgba,pad=512:512:-1:-1:color=#00000000"
                ffmpeg("-i", path, "-frames:v", "1", "-vf", square, "-c:v", "libwebp", "-quality", "80", file["path"])
            elif kind == "file":
                file["as"] = "document"
            else:
                file |= measured(path)
            if text is not None:
                file["caption"] = said(text)
            ready.append(file)
        return send(chat, len(ready), answer, files=ready)


def show_code():
    shown = None
    while True:
        status = ask("status")
        step = status["step"] or {}
        if status["linked"]:
            return {"linked": True, "state": status["state"], "allowed": status["allowed"]}
        if status["state"] == "failed":
            stop(f"{status['error']} Ask for another with: whatsapp.py link")
        if step.get("kind") == "qr" and step["code"] != shown:
            shown = step["code"]
            # By its input: what a program is started with, others on this computer can read.
            print("\033[H\033[2J" + run("qrencode", "-t", "ANSIUTF8", "-m", "2", given=shown.encode()).decode())
            print("On the phone: WhatsApp, Settings, Linked devices, Link a device. The code changes by itself.", flush=True)
        time.sleep(0.5)


def left():
    """What the helper's log counts: all that left, by kind and by whether it went to an allowed chat, and all that was
    refused. Then what of it other people were told, the calls, and what should not be there."""
    counts = {"left": collections.Counter(), "refused": collections.Counter(), "held": collections.Counter()}
    for name in ("helper.old.log", "helper.log"):
        try:
            with open(os.path.join(KEPT, name), errors="replace") as log:
                for line in log:
                    kind, _, what = line.strip().partition(": ")
                    if kind in counts:
                        # What did not leave ends with how many there were since the helper started.
                        counts[kind][what if kind == "left" else what.split(" ")[0]] += 1
        except OSError:
            pass
    told, wrong, changes, callers = collections.Counter(), [], 0, 0
    for what, count in counts["left"].items():
        kind, _, whom = what.partition(" to ")
        if kind == "receipt call -":
            callers += count
        elif kind.startswith("iq change "):
            changes += count
        elif whom == "another" and kind in BY_ITSELF:
            told[BY_ITSELF[kind]] += count
        elif re.match(r"presence (un)?subscribe ", kind) and whom == "a chat on the list":
            pass
        # Acknowledgements and questions are WhatsApp's own servers' to read, whoever's id is on them.
        elif kind.startswith("presence ") or (whom == "another" and not kind.startswith(("ack ", "iq "))):
            wrong.append(what)
    if callers:
        wrong.append("receipt call -")
    return {kind: dict(sorted(counts[kind].items())) for kind in ("left", "refused")} | {
        "others_were_told": dict(told), "calls": {"kept_from_the_caller": counts["held"]["call"], "told_the_caller": callers},
        "changes_to_the_account": changes, "wrong": wrong}


def main():
    if len(sys.argv) < 2 or sys.argv[1] in ("-h", "--help"):
        sys.exit(__doc__)
    order, given, answer = sys.argv[1], sys.argv[2:], None
    if "--answer" in given:
        at = given.index("--answer")
        if at + 1 == len(given):
            stop("--answer which message?")
        answer = given[at + 1]
        del given[at:at + 2]

    def takes(least, most=None):
        if not least <= len(given) <= (most or least):
            stop(f"{order} takes other words: see whatsapp.py --help")

    if order in ("link", "status", "prove", "shapes", "unlink"):
        takes(0)
        told = ask(order)
    elif order == "code":
        takes(0)
        told = show_code()
    elif order == "left":
        takes(0)
        told = left()
    elif order == "find":
        takes(1)
        told = ask("find", name=given[0])
    elif order == "say":
        takes(2)
        told = send(given[0], 1, answer, text=said(given[1]))
    elif order in ("picture", "video", "file"):
        takes(3)
        told = files(given[0], order, [(given[1], given[2])], answer)
    elif order == "album":
        takes(5, 41)
        if len(given) % 2 == 0:
            stop("an album takes a text for each picture")
        told = files(given[0], order, list(zip(given[1::2], given[2::2])), answer)
    elif order in ("sticker", "voice"):
        takes(2)
        after_a_text(given[0], "voice message" if order == "voice" else order)
        told = files(given[0], order, [(given[1], None)], answer)
    elif order == "react":
        takes(3)
        told = leaving(given[0]) | ask("react", chat=given[0], id=given[1], emoji=given[2])
    elif order == "edit":
        takes(3)
        text = said(given[2])
        told = leaving(given[0]) | ask("edit", chat=given[0], id=given[1], text=text)
    elif order == "delete":
        takes(2, 3)
        if given[2:] not in ([], ["--for-me"]):
            stop("delete <chat> <id> [--for-me]")
        told = leaving(given[0]) | ask("delete", chat=given[0], id=given[1], everyone=not given[2:])
    elif order == "state":
        takes(2)
        told = ask("state", chat=given[0], id=given[1])
    elif order == "show":
        takes(2)
        told = ask("show", chat=given[0])
        time.sleep(5)
        run("import", "-display", DISPLAY, "-window", "root", "-crop", CONVERSATION, "+repage", os.path.abspath(given[1]))
        os.chmod(given[1], 0o600)
    elif order == "last":
        takes(1, 2)
        told = ask("last", chat=given[0], count=int(given[1]) if given[1:] else 10)
    elif order == "fetch":
        takes(1, 3)
        told = ask("fetch", kind=given[0], count=int(given[1]) if given[1:] else 5, **({"days": int(given[2])} if given[2:] else {}))
    else:
        stop(f"no order {order}: see whatsapp.py --help")
    print(json.dumps(told, ensure_ascii=False, indent=1))


main()
