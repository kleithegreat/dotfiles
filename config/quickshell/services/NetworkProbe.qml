pragma Singleton

import QtQuick
import Quickshell.Io

// Runs only while something is looking at it.
QtObject {
    id: root

    property bool active: false

    property real gatewayPing: -1
    property real gatewayJitter: -1
    property real gatewayLoss: -1
    property real internetPing: -1
    property real internetJitter: -1
    property real internetLoss: -1
    property string dnsServer: ""
    property real dnsTime: -1

    property int signal: -1
    property string linkRate: ""
    property int channel: -1
    property real frequency: 0

    property real download: -1
    property real upload: -1
    property real idleLatency: -1
    property real loadedLatency: -1

    // [{ channel, count, strongest }]
    property var survey: []

    readonly property bool measuring: probe.running
    readonly property bool testingSpeed: speed.running

    readonly property real bloat: idleLatency > 0 && loadedLatency > 0 ? loadedLatency / idleLatency : -1
    readonly property string band: frequency >= 5900 ? "6 GHz" : frequency >= 4900 ? "5 GHz" : frequency > 0 ? "2.4 GHz" : ""

    // Bounded sample history for the sparklines.
    readonly property int span: 40
    property var gatewayHistory: []
    property var internetHistory: []
    property var signalHistory: []
    property var dnsHistory: []

    function measure() {
        if (!probe.running)
            probe.running = true;
    }

    function runSpeedTest() {
        if (!speed.running)
            speed.running = true;
    }

    function surveyChannels() {
        if (!scan.running)
            scan.running = true;
    }

    function _record(series, value) {
        if (value < 0)
            return series;
        const next = series.concat([value]);
        return next.length > span ? next.slice(next.length - span) : next;
    }

    // The properties spell "no answer" as -1.
    function _ingest(text) {
        if (text === "")
            return;
        const found = JSON.parse(text);
        gatewayPing = found.gateway.average ?? -1;
        gatewayJitter = found.gateway.jitter ?? -1;
        gatewayLoss = found.gateway.loss ?? -1;
        internetPing = found.internet.average ?? -1;
        internetJitter = found.internet.jitter ?? -1;
        internetLoss = found.internet.loss ?? -1;
        dnsServer = found.link?.dns[0] ?? "";
        dnsTime = found.dns_ms ?? -1;

        const wifi = found.link?.wifi;
        signal = wifi?.signal ?? -1;
        linkRate = wifi ? wifi.rate_mbps + " Mbit/s" : "";
        channel = wifi?.channel ?? -1;
        frequency = wifi?.frequency_mhz ?? 0;

        gatewayHistory = _record(gatewayHistory, gatewayPing);
        internetHistory = _record(internetHistory, internetPing);
        signalHistory = _record(signalHistory, signal);
        dnsHistory = _record(dnsHistory, dnsTime);
    }

    readonly property Process _probe: Process {
        id: probe
        command: ["desktopctl", "network", "probe"]
        stdout: StdioCollector {
            onStreamFinished: root._ingest(this.text)
        }
    }

    readonly property Process _speed: Process {
        id: speed
        command: ["desktopctl", "network", "speed-test"]
        stdout: StdioCollector {
            onStreamFinished: {
                if (this.text === "")
                    return;
                const found = JSON.parse(this.text);
                root.download = found.download_mbps ?? -1;
                root.upload = found.upload_mbps ?? -1;
                root.idleLatency = found.idle_ms ?? -1;
                root.loadedLatency = found.loaded_ms ?? -1;
            }
        }
    }

    readonly property Process _scan: Process {
        id: scan
        command: ["nmcli", "--terse", "--fields", "CHAN,SIGNAL", "dev", "wifi", "list", "--rescan", "no"]
        stdout: StdioCollector {
            onStreamFinished: {
                const counts = {};
                const lines = this.text.split("\n");
                for (let i = 0; i < lines.length; i++) {
                    const parts = lines[i].split(":");
                    if (parts.length < 2)
                        continue;
                    const chan = parseInt(parts[0], 10);
                    const strength = parseInt(parts[1], 10) || 0;
                    if (isNaN(chan))
                        continue;
                    if (!counts[chan])
                        counts[chan] = { channel: chan, count: 0, strongest: 0 };
                    counts[chan].count++;
                    counts[chan].strongest = Math.max(counts[chan].strongest, strength);
                }

                const listed = [];
                for (const key in counts)
                    listed.push(counts[key]);
                listed.sort((a, b) => a.channel - b.channel);
                root.survey = listed;
            }
        }
    }

    readonly property Timer _poll: Timer {
        interval: 6000
        running: root.active
        repeat: true
        triggeredOnStart: true
        onTriggered: root.measure()
    }
}
