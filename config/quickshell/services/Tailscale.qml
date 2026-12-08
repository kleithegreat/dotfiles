pragma Singleton

import QtQuick
import Quickshell.Io

QtObject {
    id: root

    // Running · Stopped · NeedsLogin · NoState
    property string state: "Stopped"
    property string ip: ""
    property string tailnet: ""
    property string pending: ""

    readonly property bool up: state === "Running"
    readonly property bool busy: pending !== "" || action.running

    property int _watchers: 0

    function watch() {
        _watchers += 1;
        if (_watchers === 1)
            refresh();
    }

    function unwatch() {
        _watchers = Math.max(0, _watchers - 1);
    }

    function refresh() {
        status.trigger();
    }

    function set(enabled) {
        if (busy)
            return;
        pending = enabled ? "up" : "down";
        state = enabled ? "Running" : "Stopped";
        action.command = ["tailscale", enabled ? "up" : "down"];
        action.running = true;
    }

    function toggle() {
        set(!up);
    }

    readonly property JsonCommand _status: JsonCommand {
        id: status
        command: ["tailscale", "status", "--json"]
        onParsed: data => {
            if (action.running || root.pending !== "")
                return;
            root.state = data.BackendState || "NoState";
            root.ip = (data.TailscaleIPs || [])[0] || "";
            root.tailnet = data.MagicDNSSuffix || "";
            root.pending = "";
        }
        onFailed: {
            if (!action.running && root.pending === "")
                root.state = "NoState";
        }
    }

    readonly property Process _command: Process {
        id: action
        stderr: StdioCollector {
            id: failure
        }
        onExited: code => {
            root.pending = "";
            if (code !== 0)
                Toast.failure(failure.text, "Tailscale command failed");
            root.refresh();
        }
    }

    readonly property Timer _poll: Timer {
        interval: 15000
        running: root._watchers > 0
        repeat: true
        onTriggered: root.refresh()
    }
}
