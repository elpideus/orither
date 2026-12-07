#!/usr/bin/env python3
"""A test board for the Wireless Monitor spike, run inside tools/testbed/monitor.sh.

Opens a fullscreen window on one output (by connector name) or on every output, keeps it
moving so the compositor renders a new picture every frame (scrolling text and sliding
blocks, roughly what a desktop shows), and logs touch, pointer and button events as JSON
lines with the window-local position and the window's size.

    board.py [--connector NAME|all] [--still] [--log FILE]
"""
import argparse
import json
import math
import sys
import time

import gi

gi.require_version("Gtk", "4.0")
gi.require_version("Gdk", "4.0")
from gi.repository import Gdk, Gio, GLib, Gtk  # noqa: E402

LOGGED = {
    Gdk.EventType.TOUCH_BEGIN: "touch-begin",
    Gdk.EventType.TOUCH_UPDATE: "touch-update",
    Gdk.EventType.TOUCH_END: "touch-end",
    Gdk.EventType.TOUCH_CANCEL: "touch-cancel",
    Gdk.EventType.MOTION_NOTIFY: "motion",
    Gdk.EventType.BUTTON_PRESS: "button-press",
    Gdk.EventType.BUTTON_RELEASE: "button-release",
}
WORDS = ("fn main() { let monitor = Portal::connect(Some(\"dev.orither.desktop\"))?; "
         "the quick brown fox jumps over the lazy dog 0123456789 ").split()


def position(event):
    got = event.get_position()
    if isinstance(got, tuple) and len(got) == 3:
        return got[1], got[2]
    return got[0], got[1]


class Board:
    def __init__(self, app, monitor, still, log):
        self.connector = monitor.get_connector() or "?"
        self.log = log
        self.frames = 0
        self.window = Gtk.ApplicationWindow(application=app, title=f"board {self.connector}")
        self.area = Gtk.DrawingArea()
        self.area.set_draw_func(self.draw)
        self.window.set_child(self.area)
        events = Gtk.EventControllerLegacy()
        events.connect("event", self.on_event)
        self.area.add_controller(events)
        self.window.fullscreen_on_monitor(monitor)
        self.window.present()
        if not still:
            self.area.add_tick_callback(lambda area, clock: area.queue_draw() or True)

    def on_event(self, controller, event):
        # PyGObject hands the legacy controller's handler None; the controller still has it.
        event = event or controller.get_current_event()
        if event is None:
            return False
        kind = LOGGED.get(event.get_event_type())
        if kind:
            x, y = position(event)
            sequence = event.get_event_sequence()
            entry = {"t": round(time.monotonic(), 4), "connector": self.connector, "event": kind,
                     "x": round(x, 1), "y": round(y, 1), "width": self.area.get_width(),
                     "height": self.area.get_height(), "touch": hash(sequence) if sequence else None}
            print(json.dumps(entry), file=self.log, flush=True)
        return False

    def draw(self, area, cr, width, height):
        self.frames += 1
        t = time.monotonic()
        cr.set_source_rgb(0.11, 0.12, 0.14)
        cr.paint()
        # Lines of text scrolling up, as in an editor or a terminal.
        cr.set_font_size(18)
        line_height = 26
        offset = (t * 120) % line_height
        for row in range(int(height / line_height) + 2):
            n = row + int(t * 120 / line_height)
            words = [WORDS[(n * 7 + i) % len(WORDS)] for i in range(12)]
            cr.set_source_rgb(0.75, 0.8, 0.85) if n % 5 else cr.set_source_rgb(0.95, 0.6, 0.4)
            cr.move_to(40, row * line_height - offset)
            cr.show_text(" ".join(words))
        # Blocks sliding across, as windows being dragged.
        for i in range(4):
            x = (math.sin(t * (0.6 + i * 0.25)) * 0.5 + 0.5) * (width - 300)
            y = 80 + i * (height - 200) / 4
            cr.set_source_rgba(0.2 + i * 0.2, 0.5, 0.9 - i * 0.2, 0.85)
            cr.rectangle(x, y, 300, 140)
            cr.fill()
        cr.set_source_rgb(1, 1, 1)
        cr.set_font_size(48)
        cr.move_to(width - 520, 80)
        cr.show_text(f"{self.connector} {self.frames}")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--connector", default="all")
    parser.add_argument("--still", action="store_true")
    parser.add_argument("--log")
    args = parser.parse_args()
    log = open(args.log, "a", buffering=1) if args.log else sys.stdout
    # One board per process, even with several running.
    app = Gtk.Application(application_id="dev.orither.MonitorBoard", flags=Gio.ApplicationFlags.NON_UNIQUE)
    boards = []

    def activate(app):
        monitors = Gdk.Display.get_default().get_monitors()
        for i in range(monitors.get_n_items()):
            monitor = monitors.get_item(i)
            if args.connector in ("all", monitor.get_connector()):
                boards.append(Board(app, monitor, args.still, log))
        names = [board.connector for board in boards]
        all_names = [monitors.get_item(i).get_connector() for i in range(monitors.get_n_items())]
        print(json.dumps({"boards": names, "monitors": all_names}), file=log, flush=True)
        if not boards:
            GLib.idle_add(app.quit)

    app.connect("activate", activate)
    app.run([])


if __name__ == "__main__":
    main()
