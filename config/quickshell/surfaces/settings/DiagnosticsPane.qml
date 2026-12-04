import QtQuick
import QtQuick.Layouts
import Quickshell.Io
import qs
import qs.ui as Ui
import qs.services as Sys

Ui.Scroll {
    id: root

    contentHeight: body.height

    property var daemonSubsystems: []
    property int daemonPid: 0
    property int daemonUptime: 0
    property int daemonSubscribers: 0

    function refreshDaemon() {
        if (!daemonStatus.running)
            daemonStatus.running = true;
    }

    function ingestSubsystems(map) {
        const listed = [];
        for (const name in map) {
            const item = map[name];
            listed.push({
                name: name,
                state: item.state || "unknown",
                lastError: item.last_error || "",
                restarts: item.restarts || 0
            });
        }
        listed.sort((a, b) => a.name.localeCompare(b.name));
        root.daemonSubsystems = listed;
    }

    function formatUptime(secs) {
        const h = Math.floor(secs / 3600);
        const m = Math.floor((secs % 3600) / 60);
        return h > 0 ? h + "h " + m + "m" : m + "m";
    }

    Component.onCompleted: {
        Sys.NetworkProbe.active = true;
        Sys.NetworkProbe.surveyChannels();
        refreshDaemon();
    }
    Component.onDestruction: Sys.NetworkProbe.active = false

    Connections {
        target: Sys.Desktopctl
        function onDaemonChanged(data) {
            if (data.subsystems)
                root.ingestSubsystems(data.subsystems);
        }
    }

    Process {
        id: daemonStatus
        command: ["desktopctl", "daemon", "status", "--json"]
        stdout: StdioCollector {
            onStreamFinished: {
                try {
                    const data = JSON.parse(this.text);
                    root.daemonPid = data.pid || 0;
                    root.daemonUptime = data.uptime_secs || 0;
                    root.daemonSubscribers = data.subscribers || 0;
                    root.ingestSubsystems(data.subsystems || {});
                } catch (e) {
                    root.daemonSubsystems = [];
                }
            }
        }
    }

    function verdict(value, good, fair) {
        if (value < 0)
            return { label: "Not measured", color: Theme.textTertiary };
        if (value <= good)
            return { label: "Good", color: Theme.positive };
        if (value <= fair)
            return { label: "Fair", color: Theme.caution };
        return { label: "Poor", color: Theme.critical };
    }

    function strength(value, good, fair) {
        if (value < 0)
            return { label: "Not measured", color: Theme.textTertiary };
        if (value >= good)
            return { label: "Good", color: Theme.positive };
        if (value >= fair)
            return { label: "Fair", color: Theme.caution };
        return { label: "Weak", color: Theme.critical };
    }

    function ms(value) {
        return value < 0 ? "—" : value.toFixed(1) + " ms";
    }

    readonly property var latency: {
        const worst = Math.max(Sys.NetworkProbe.gatewayLoss, Sys.NetworkProbe.internetLoss);
        if (worst > 2)
            return { label: "Packet loss", color: Theme.critical };
        return verdict(Sys.NetworkProbe.internetPing, 40, 90);
    }

    ColumnLayout {
        id: body
        width: root.width
        spacing: Metrics.s4

        // ── Network Vitals ─────────────────────────────────────────────────
        ColumnLayout {
            Layout.fillWidth: true
            spacing: Metrics.s2

            RowLayout {
                Layout.fillWidth: true
                Layout.leftMargin: Metrics.s3
                Layout.rightMargin: Metrics.s1

                Ui.Label {
                    Layout.fillWidth: true
                    text: "Network Vitals"
                    role: "section"
                }

                Ui.Label {
                    text: Sys.NetworkProbe.measuring ? "Probing…" : root.latency.label
                    role: "caption"
                    color: Sys.NetworkProbe.measuring ? Theme.textTertiary : root.latency.color
                }
            }

            GridLayout {
                Layout.fillWidth: true
                columns: 2
                columnSpacing: Metrics.s2
                rowSpacing: Metrics.s2

                Ui.StatCard {
                    Layout.fillWidth: true
                    title: "Internet"
                    value: root.ms(Sys.NetworkProbe.internetPing)
                    detail: "jitter " + root.ms(Sys.NetworkProbe.internetJitter) + (Sys.NetworkProbe.internetLoss > 0 ? " · " + Sys.NetworkProbe.internetLoss + "% loss" : "")
                    statusColor: root.latency.color
                    samples: Sys.NetworkProbe.internetHistory
                }

                Ui.StatCard {
                    Layout.fillWidth: true
                    title: "Router"
                    value: root.ms(Sys.NetworkProbe.gatewayPing)
                    detail: "jitter " + root.ms(Sys.NetworkProbe.gatewayJitter) + (Sys.NetworkProbe.gatewayLoss > 0 ? " · " + Sys.NetworkProbe.gatewayLoss + "% loss" : "")
                    statusColor: root.verdict(Sys.NetworkProbe.gatewayPing, 5, 20).color
                    samples: Sys.NetworkProbe.gatewayHistory
                }

                Ui.StatCard {
                    Layout.fillWidth: true
                    title: "DNS"
                    value: Sys.NetworkProbe.dnsTime < 0 ? "—" : Math.round(Sys.NetworkProbe.dnsTime) + " ms"
                    detail: Sys.NetworkProbe.dnsServer !== "" ? Sys.NetworkProbe.dnsServer : "No resolver"
                    statusColor: root.verdict(Sys.NetworkProbe.dnsTime, 30, 90).color
                    samples: Sys.NetworkProbe.dnsHistory
                }

                Ui.StatCard {
                    Layout.fillWidth: true
                    title: Sys.Network.linkType === "wifi" ? "Wi-Fi Signal" : "Link"
                    value: Sys.Network.linkType === "wifi"
                        ? (Sys.NetworkProbe.signal < 0 ? "—" : Sys.NetworkProbe.signal + "%")
                        : (Sys.Network.ethernetSpeed !== "" ? Sys.Network.ethernetSpeed + " Mb/s" : (Sys.Network.online ? "Wired" : "Offline"))
                    detail: Sys.Network.linkType === "wifi"
                        ? (Sys.NetworkProbe.band + (Sys.NetworkProbe.channel > 0 ? " · Ch " + Sys.NetworkProbe.channel : "") + (Sys.NetworkProbe.linkRate !== "" ? " · " + Sys.NetworkProbe.linkRate : ""))
                        : (Sys.Network.ethernetDuplex !== "" ? Sys.Network.ethernetDuplex : Sys.Network.device)
                    statusColor: Sys.Network.linkType === "wifi"
                        ? root.strength(Sys.NetworkProbe.signal, 65, 40).color
                        : (Sys.Network.online ? Theme.positive : Theme.textTertiary)
                    samples: Sys.Network.linkType === "wifi" ? Sys.NetworkProbe.signalHistory : []
                }
            }
        }

        // ── Throughput & Bufferbloat ───────────────────────────────────────
        Ui.Group {
            title: "Throughput"

            Ui.ListRow {
                Layout.fillWidth: true
                icon: "speed"
                title: "Speed & Bufferbloat"
                subtitle: Sys.NetworkProbe.testingSpeed ? "Running transfer…" : Sys.NetworkProbe.bloat > 0 ? "Idle " + root.ms(Sys.NetworkProbe.idleLatency) + " → Loaded " + root.ms(Sys.NetworkProbe.loadedLatency) : "Ready"
                interactive: false

                RowLayout {
                    anchors.verticalCenter: parent.verticalCenter
                    spacing: Metrics.s2

                    Ui.Ring {
                        implicitWidth: 18
                        implicitHeight: 18
                        thickness: 2
                        busy: true
                        visible: Sys.NetworkProbe.testingSpeed
                    }

                    Ui.Button {
                        text: Sys.NetworkProbe.testingSpeed ? "Testing" : "Run Test"
                        variant: "tinted"
                        interactive: !Sys.NetworkProbe.testingSpeed
                        onClicked: Sys.NetworkProbe.runSpeedTest()
                    }
                }
            }

            Ui.Divider {
                inset: Metrics.rowInset
            }

            RowLayout {
                Layout.fillWidth: true
                Layout.margins: Metrics.s3
                spacing: Metrics.s3

                ColumnLayout {
                    Layout.fillWidth: true
                    Layout.preferredWidth: 1
                    spacing: 2

                    Ui.Label {
                        text: "Download"
                        role: "section"
                    }

                    RowLayout {
                        spacing: Metrics.s1

                        Ui.Label {
                            text: Sys.NetworkProbe.download < 0 ? "—" : Math.round(Sys.NetworkProbe.download)
                            role: "title"
                            numeric: true
                        }

                        Ui.Label {
                            text: "Mb/s"
                            role: "caption"
                            visible: Sys.NetworkProbe.download >= 0
                            Layout.alignment: Qt.AlignBaseline
                        }
                    }
                }

                Rectangle {
                    Layout.preferredWidth: Metrics.hairline
                    Layout.fillHeight: true
                    color: Theme.separator
                }

                ColumnLayout {
                    Layout.fillWidth: true
                    Layout.preferredWidth: 1
                    spacing: 2

                    Ui.Label {
                        text: "Upload"
                        role: "section"
                    }

                    RowLayout {
                        spacing: Metrics.s1

                        Ui.Label {
                            text: Sys.NetworkProbe.upload < 0 ? "—" : Math.round(Sys.NetworkProbe.upload)
                            role: "title"
                            numeric: true
                        }

                        Ui.Label {
                            text: "Mb/s"
                            role: "caption"
                            visible: Sys.NetworkProbe.upload >= 0
                            Layout.alignment: Qt.AlignBaseline
                        }
                    }
                }

                Rectangle {
                    Layout.preferredWidth: Metrics.hairline
                    Layout.fillHeight: true
                    color: Theme.separator
                }

                ColumnLayout {
                    Layout.fillWidth: true
                    Layout.preferredWidth: 1
                    spacing: 2

                    Ui.Label {
                        text: "Bufferbloat"
                        role: "section"
                    }

                    RowLayout {
                        spacing: Metrics.s2

                        Ui.Label {
                            text: Sys.NetworkProbe.bloat > 0 ? Sys.NetworkProbe.bloat.toFixed(1) + "×" : "—"
                            role: "title"
                            numeric: true
                            color: Sys.NetworkProbe.bloat > 0 ? root.verdict(Sys.NetworkProbe.bloat, 1.3, 2.0).color : Theme.text
                        }

                        Ui.Label {
                            text: Sys.NetworkProbe.bloat > 0 ? root.verdict(Sys.NetworkProbe.bloat, 1.3, 2.0).label : ""
                            role: "caption"
                            color: root.verdict(Sys.NetworkProbe.bloat, 1.3, 2.0).color
                            visible: Sys.NetworkProbe.bloat > 0
                        }
                    }
                }
            }
        }

        // ── Wi-Fi Channels ─────────────────────────────────────────────────
        ColumnLayout {
            Layout.fillWidth: true
            visible: Sys.Network.linkType === "wifi" && Sys.NetworkProbe.survey.length > 0
            spacing: Metrics.s1

            RowLayout {
                Layout.fillWidth: true
                Layout.leftMargin: Metrics.s3
                Layout.rightMargin: Metrics.s1

                Ui.Label {
                    Layout.fillWidth: true
                    text: "Wi-Fi Channels"
                    role: "section"
                }

                Ui.IconButton {
                    name: "refresh"
                    iconSize: Metrics.iconSm
                    size: Metrics.s6
                    onClicked: Sys.NetworkProbe.surveyChannels()
                }
            }

            Ui.Card {
                Layout.fillWidth: true
                implicitHeight: chanCol.implicitHeight + Metrics.s1 * 2

                ColumnLayout {
                    id: chanCol
                    anchors.left: parent.left
                    anchors.right: parent.right
                    anchors.top: parent.top
                    anchors.margins: Metrics.s1
                    spacing: 0

                    Repeater {
                        model: Sys.NetworkProbe.survey

                        ColumnLayout {
                            id: chan
                            required property var modelData
                            required property int index
                            readonly property bool activeChannel: modelData.channel === Sys.NetworkProbe.channel

                            Layout.fillWidth: true
                            spacing: 0

                            Ui.Divider {
                                inset: Metrics.rowInset
                                visible: chan.index > 0
                            }

                            Ui.ListRow {
                                Layout.fillWidth: true
                                title: "Channel " + chan.modelData.channel
                                subtitle: chan.modelData.count + (chan.modelData.count === 1 ? " network" : " networks")
                                interactive: false
                                tint: chan.activeChannel ? Theme.accentSoft : "transparent"

                                RowLayout {
                                    anchors.verticalCenter: parent.verticalCenter
                                    spacing: Metrics.s3

                                    Rectangle {
                                        Layout.preferredWidth: activeTag.implicitWidth + Metrics.s2 * 2
                                        Layout.preferredHeight: 20
                                        radius: Metrics.rPill
                                        color: Theme.accent
                                        visible: chan.activeChannel
                                        antialiasing: true

                                        Ui.Label {
                                            id: activeTag
                                            anchors.centerIn: parent
                                            text: "Active"
                                            role: "caption"
                                            font.weight: Theme.weightMedium
                                            color: Theme.onAccent
                                        }
                                    }

                                    Ui.Meter {
                                        fraction: chan.modelData.strongest / 100
                                        fill: chan.activeChannel ? Theme.accent : Theme.textQuaternary
                                    }

                                    Ui.Label {
                                        text: chan.modelData.strongest + "%"
                                        role: "caption"
                                        numeric: true
                                        horizontalAlignment: Text.AlignRight
                                        Layout.preferredWidth: Metrics.s8
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        // ── Desktop Daemon ─────────────────────────────────────────────────
        Ui.Group {
            title: "Desktop Daemon"

            Ui.ListRow {
                Layout.fillWidth: true
                icon: "stethoscope"
                iconColor: Sys.Desktopctl.ready ? Theme.positive : Theme.critical
                title: Sys.Desktopctl.ready ? "Connected" : "Disconnected"
                subtitle: root.daemonPid > 0 ? "PID " + root.daemonPid + " · up " + root.formatUptime(root.daemonUptime) + " · " + root.daemonSubscribers + " clients" : "Socket unavailable"
                interactive: false

                Ui.IconButton {
                    anchors.verticalCenter: parent.verticalCenter
                    name: "refresh"
                    iconSize: Metrics.iconSm
                    size: Metrics.s6
                    interactive: !daemonStatus.running
                    onClicked: root.refreshDaemon()
                }
            }

            Ui.Divider {
                inset: Metrics.rowInset
                visible: root.daemonSubsystems.length > 0
            }

            GridLayout {
                Layout.fillWidth: true
                Layout.margins: Metrics.s2
                columns: 2
                columnSpacing: Metrics.s2
                rowSpacing: Metrics.s1
                visible: root.daemonSubsystems.length > 0

                Repeater {
                    model: root.daemonSubsystems

                    Rectangle {
                        id: subCell
                        required property var modelData
                        readonly property color dotColor: modelData.state === "running" ? Theme.positive : modelData.state === "degraded" ? Theme.critical : Theme.textQuaternary

                        Layout.fillWidth: true
                        implicitHeight: 34
                        radius: Metrics.rControl
                        color: Theme.fillTrack
                        antialiasing: true

                        RowLayout {
                            anchors.fill: parent
                            anchors.leftMargin: Metrics.s2 + 2
                            anchors.rightMargin: Metrics.s2 + 2
                            spacing: Metrics.s2

                            Rectangle {
                                Layout.preferredWidth: 7
                                Layout.preferredHeight: 7
                                radius: 3.5
                                color: subCell.dotColor
                                antialiasing: true
                            }

                            Ui.Label {
                                Layout.fillWidth: true
                                text: subCell.modelData.name
                                role: "callout"
                                color: Theme.text
                                elide: Text.ElideRight
                            }

                            Ui.Label {
                                text: subCell.modelData.lastError !== "" ? subCell.modelData.state : (subCell.modelData.restarts > 0 ? subCell.modelData.restarts + "×" : subCell.modelData.state)
                                role: "caption"
                                color: subCell.modelData.state === "running" ? Theme.textTertiary : subCell.dotColor
                            }
                        }
                    }
                }
            }
        }
    }
}
