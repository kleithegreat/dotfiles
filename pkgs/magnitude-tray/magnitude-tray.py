#!/usr/bin/env python3
# A bare SNI, not libayatana-appindicator: that exposes no Activate, so a left click in the bar did nothing.
import subprocess

from gi.repository import Gio, GLib

ITEM_PATH = "/StatusNotifierItem"
MENU_PATH = "/Menu"
WATCHER = "org.kde.StatusNotifierWatcher"

NODE = Gio.DBusNodeInfo.new_for_xml("""
<node>
  <interface name="org.kde.StatusNotifierItem">
    <property name="Category" type="s" access="read"/>
    <property name="Id" type="s" access="read"/>
    <property name="Title" type="s" access="read"/>
    <property name="Status" type="s" access="read"/>
    <property name="IconName" type="s" access="read"/>
    <property name="ItemIsMenu" type="b" access="read"/>
    <property name="Menu" type="o" access="read"/>
    <method name="Activate">
      <arg type="i" direction="in"/>
      <arg type="i" direction="in"/>
    </method>
  </interface>
  <interface name="com.canonical.dbusmenu">
    <property name="Version" type="u" access="read"/>
    <property name="Status" type="s" access="read"/>
    <method name="GetLayout">
      <arg type="i" direction="in"/>
      <arg type="i" direction="in"/>
      <arg type="as" direction="in"/>
      <arg type="u" direction="out"/>
      <arg type="(ia{sv}av)" direction="out"/>
    </method>
    <method name="GetGroupProperties">
      <arg type="ai" direction="in"/>
      <arg type="as" direction="in"/>
      <arg type="a(ia{sv})" direction="out"/>
    </method>
    <method name="Event">
      <arg type="i" direction="in"/>
      <arg type="s" direction="in"/>
      <arg type="v" direction="in"/>
      <arg type="u" direction="in"/>
    </method>
    <method name="AboutToShow">
      <arg type="i" direction="in"/>
      <arg type="b" direction="out"/>
    </method>
  </interface>
</node>
""")


def open_app():
    subprocess.Popen(["@magnitude@", "app", "open"])


def stop_server():
    # Stopping the server stops this unit too, so never wait on the job.
    subprocess.Popen(["@systemctl@", "--user", "--no-block", "stop", "magnitude-serve.service"])


ENTRIES = {1: ("Open Magnitude", open_app), 2: ("Stop Server", stop_server)}

PROPERTIES = {
    "org.kde.StatusNotifierItem": {
        "Category": GLib.Variant("s", "ApplicationStatus"),
        "Id": GLib.Variant("s", "magnitude"),
        "Title": GLib.Variant("s", "Magnitude"),
        "Status": GLib.Variant("s", "Active"),
        "IconName": GLib.Variant("s", "magnitude"),
        "ItemIsMenu": GLib.Variant("b", False),
        "Menu": GLib.Variant("o", MENU_PATH),
    },
    "com.canonical.dbusmenu": {
        "Version": GLib.Variant("u", 3),
        "Status": GLib.Variant("s", "normal"),
    },
}


def entry_properties(entry_id):
    if entry_id == 0:
        return {"children-display": GLib.Variant("s", "submenu")}
    return {"label": GLib.Variant("s", ENTRIES[entry_id][0])}


def layout():
    children = [
        GLib.Variant("(ia{sv}av)", (entry_id, entry_properties(entry_id), []))
        for entry_id in ENTRIES
    ]
    return (0, entry_properties(0), children)


def on_call(connection, sender, path, interface, method, args, invocation):
    match method:
        case "Activate":
            open_app()
            invocation.return_value(None)
        case "GetLayout":
            invocation.return_value(GLib.Variant("(u(ia{sv}av))", (1, layout())))
        case "GetGroupProperties":
            known = [0, *ENTRIES]
            groups = [(entry_id, entry_properties(entry_id)) for entry_id in args[0] or known if entry_id in known]
            invocation.return_value(GLib.Variant("(a(ia{sv}))", (groups,)))
        case "Event":
            entry_id, event = args[0], args[1]
            if event == "clicked" and entry_id in ENTRIES:
                ENTRIES[entry_id][1]()
            invocation.return_value(None)
        case "AboutToShow":
            invocation.return_value(GLib.Variant("(b)", (False,)))


def on_get(connection, sender, path, interface, name):
    return PROPERTIES[interface][name]


def register(connection, name, owner):
    connection.call(
        WATCHER, "/StatusNotifierWatcher", WATCHER, "RegisterStatusNotifierItem",
        GLib.Variant("(s)", (connection.get_unique_name(),)),
        None, Gio.DBusCallFlags.NONE, -1, None, None,
    )


bus = Gio.bus_get_sync(Gio.BusType.SESSION)
bus.register_object(ITEM_PATH, NODE.lookup_interface("org.kde.StatusNotifierItem"), on_call, on_get, None)
bus.register_object(MENU_PATH, NODE.lookup_interface("com.canonical.dbusmenu"), on_call, on_get, None)
# The watcher lives in the bar, which restarts independently of this item.
Gio.bus_watch_name_on_connection(bus, WATCHER, Gio.BusNameWatcherFlags.NONE, register, None)
GLib.MainLoop().run()
