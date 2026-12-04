pragma Singleton

import QtQuick
import Quickshell
import Quickshell.Io

// The daemon link: subscription in, `desktopctl` commands out ([[quickshell]]).
QtObject {
    id: root

    readonly property bool ready: link.item !== null && link.item.connected

    onReadyChanged: {
        if (!ready)
            return;
        link.item.write(JSON.stringify({ method: "subscribe" }) + "\n");
        link.item.flush();
    }

    signal themeChanged(var state, var changedKeys)
    signal presetsChanged(var presets)
    signal nightLightChanged(var status)
    signal brightnessChanged(var payload)
    signal inputChanged(var state)
    signal monitorsChanged(var status)
    signal sessionChanged(var status)
    signal airpodsChanged(var status)
    signal airdropChanged(var status)
    signal airdropReceived(var data)
    signal airdropFailed(var data)
    signal fnLockChanged(var data)
    signal powerChanged(var history)
    signal focusChanged(var summary)
    signal daemonChanged(var data)

    function _dispatch(line) {
        const text = String(line).trim();
        if (text === "")
            return;

        let message;
        try {
            message = JSON.parse(text);
        } catch (e) {
            return;
        }

        // Replies carry `ok`; only pushed events carry `event`.
        if (message.event === undefined)
            return;

        const data = message.data || {};
        switch (message.event) {
        case "theme.changed":
            themeChanged(data.state || {}, data.changed_keys || []);
            break;
        case "theme.presets_changed":
            presetsChanged(data.presets || []);
            break;
        case "night_light.changed":
            nightLightChanged(data);
            break;
        case "brightness.changed":
            brightnessChanged(data);
            break;
        case "hypr_input.changed":
            inputChanged(data);
            break;
        case "hypr_monitors.changed":
            monitorsChanged(data);
            break;
        case "session.changed":
            sessionChanged(data);
            break;
        case "airpods.changed":
            airpodsChanged(data);
            break;
        case "airdrop.changed":
            airdropChanged(data);
            break;
        case "airdrop.received":
            airdropReceived(data);
            break;
        case "airdrop.failed":
            airdropFailed(data);
            break;
        case "fn_lock.changed":
            fnLockChanged(data);
            break;
        case "power.changed":
            powerChanged(data);
            break;
        case "focus.changed":
            focusChanged(data);
            break;
        case "daemon.changed":
            daemonChanged(data);
            break;
        }
    }

    readonly property Loader _link: Loader {
        id: link
        sourceComponent: Socket {
            path: Quickshell.env("XDG_RUNTIME_DIR") + "/desktopctl.sock"
            connected: true
            parser: SplitParser {
                onRead: data => root._dispatch(data)
            }
        }
    }

    // A failed Socket never reconnects; each attempt gets a fresh one ([[quickshell]]).
    readonly property Timer _retry: Timer {
        interval: 1000
        repeat: true
        running: !root.ready
        onTriggered: {
            link.active = false;
            link.active = true;
        }
    }
}
