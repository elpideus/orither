#!/usr/bin/env python3
"""The notification service of the test desktop session, which has none: it writes each
notification down, and can click one as a person would.

notifyd.py serve            on the session bus of DBUS_SESSION_BUS_ADDRESS, one JSON line each on stdout
notifyd.py click <id> [button]   clicks that notification, or presses its button
notifyd.py hold yes|no      says as KDE does, in `Inhibited`, that notifications are held back for now
"""
import json
import sys
import time

from gi.repository import Gio, GLib

NAME, PATH = "org.freedesktop.Notifications", "/org/freedesktop/Notifications"
XML = """<node>
<interface name="org.freedesktop.Notifications">
  <method name="Notify">
    <arg type="s" direction="in"/><arg type="u" direction="in"/><arg type="s" direction="in"/>
    <arg type="s" direction="in"/><arg type="s" direction="in"/><arg type="as" direction="in"/>
    <arg type="a{sv}" direction="in"/><arg type="i" direction="in"/><arg type="u" direction="out"/>
  </method>
  <method name="CloseNotification"><arg type="u" direction="in"/></method>
  <method name="GetCapabilities"><arg type="as" direction="out"/></method>
  <method name="GetServerInformation">
    <arg type="s" direction="out"/><arg type="s" direction="out"/><arg type="s" direction="out"/><arg type="s" direction="out"/>
  </method>
  <method name="Click"><arg type="u" direction="in"/><arg type="s" direction="in"/></method>
  <method name="Hold"><arg type="b" direction="in"/></method>
  <property name="Inhibited" type="b" access="read"/>
  <signal name="NotificationClosed"><arg type="u"/><arg type="u"/></signal>
  <signal name="ActionInvoked"><arg type="u"/><arg type="s"/></signal>
</interface>
</node>"""


def say(**line):
    print(json.dumps({"time": time.strftime("%H:%M:%S"), **line}, ensure_ascii=False), flush=True)


def serve():
    last = 0
    held = False

    def closed(connection, key, reason):
        connection.emit_signal(None, PATH, NAME, "NotificationClosed", GLib.Variant("(uu)", (key, reason)))

    def called(connection, _sender, _path, _interface, method, parameters, invocation):
        nonlocal last, held
        if method == "Notify":
            app, replaces, _icon, summary, body, actions, hints, expires = parameters.unpack()
            if not replaces:
                last += 1
            key = replaces or last
            say(id=key, app=app, summary=summary, body=body, actions=actions, urgency=hints.get("urgency"), expires=expires)
            invocation.return_value(GLib.Variant("(u)", (key,)))
        elif method == "CloseNotification":
            (key,) = parameters.unpack()
            say(closed=key)
            invocation.return_value(None)
            closed(connection, key, 3)
        elif method == "Click":
            key, action = parameters.unpack()
            say(clicked=key, action=action)
            invocation.return_value(None)
            connection.emit_signal(None, PATH, NAME, "ActionInvoked", GLib.Variant("(us)", (key, action)))
        elif method == "Hold":
            (held,) = parameters.unpack()
            say(held=held)
            invocation.return_value(None)
        elif method == "GetCapabilities":
            invocation.return_value(GLib.Variant("(as)", (["actions", "body", "body-markup", "persistence"],)))
        else:
            invocation.return_value(GLib.Variant("(ssss)", ("orither-testbed", "orither", "1", "1.2")))

    bus = Gio.bus_get_sync(Gio.BusType.SESSION)
    bus.register_object(PATH, Gio.DBusNodeInfo.new_for_xml(XML).interfaces[0], called, lambda *_: GLib.Variant("b", held), None)
    loop = GLib.MainLoop()
    Gio.bus_own_name_on_connection(bus, NAME, Gio.BusNameOwnerFlags.NONE, None, lambda *_: loop.quit())
    loop.run()


def ask(method, arguments):
    bus = Gio.bus_get_sync(Gio.BusType.SESSION)
    bus.call_sync(NAME, PATH, NAME, method, arguments, None, Gio.DBusCallFlags.NONE, 5000, None)


if sys.argv[1] == "serve":
    serve()
elif sys.argv[1] == "hold":
    ask("Hold", GLib.Variant("(b)", (sys.argv[2] == "yes",)))
else:
    ask("Click", GLib.Variant("(us)", (int(sys.argv[2]), sys.argv[3] if len(sys.argv) > 3 else "default")))
