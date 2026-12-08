import QtQuick
import QtQuick.Layouts
import qs
import qs.ui as Ui
import qs.services as Sys

Drawer {
    id: root

    required property ShellState state

    shown: state.isOpen("control")
    contentHeight: stack.implicitHeight

    property bool _watchingTailscale: false

    onShownChanged: {
        if (shown && !_watchingTailscale) {
            _watchingTailscale = true;
            Sys.Tailscale.watch();
        } else if (!shown && _watchingTailscale) {
            _watchingTailscale = false;
            Sys.Tailscale.unwatch();
        }
    }

    Component.onDestruction: {
        if (_watchingTailscale) {
            _watchingTailscale = false;
            Sys.Tailscale.unwatch();
        }
    }

    ColumnLayout {
        id: stack
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.top: parent.top
        spacing: Metrics.s3

        GridLayout {
            Layout.fillWidth: true
            columns: 2
            columnSpacing: Metrics.s2
            rowSpacing: Metrics.s2

            Ui.Tile {
                Layout.fillWidth: true
                icon: Sys.Network.icon
                title: "Wi-Fi"
                detail: Sys.Network.wifiRadio ? Sys.Network.linkType === "wifi" ? Sys.Network.ssid : "Not connected" : "Off"
                on: Sys.Network.wifiRadio
                pending: Sys.Network.radioBusy
                expandable: true
                onClicked: Sys.Network.toggleWifiRadio()
                onExpand: root.state.showSettings("Network")
            }

            Ui.Tile {
                Layout.fillWidth: true
                visible: Sys.Bluetooth.available
                icon: Sys.Bluetooth.icon
                title: "Bluetooth"
                detail: Sys.Bluetooth.label
                on: Sys.Bluetooth.powered
                expandable: true
                onClicked: Sys.Bluetooth.togglePower()
                onExpand: root.state.showSettings("Bluetooth")
            }

            Ui.Tile {
                Layout.fillWidth: true
                visible: Sys.AirDrop.available
                icon: "airdrop"
                title: "AirDrop"
                detail: Sys.AirDrop.visible_ ? "Everyone · " + Sys.AirDrop.minutesLeft + " min" : Sys.AirDrop.pausesWifi ? "Off · pauses Wi-Fi" : "Off"
                on: Sys.AirDrop.visible_
                pending: Sys.AirDrop.busy
                onClicked: Sys.AirDrop.setVisible(!Sys.AirDrop.visible_)
            }

            Ui.Tile {
                Layout.fillWidth: true
                icon: "shield-lock"
                title: "Mullvad"
                detail: Sys.Mullvad.connected ? Sys.Mullvad.location : Sys.Mullvad.state === "connecting" ? "Connecting" : "Off"
                on: Sys.Mullvad.connected
                pending: Sys.Mullvad.busy
                expandable: true
                onClicked: Sys.Mullvad.toggle()
                onExpand: root.state.showSettings("Network")
            }

            Ui.Tile {
                Layout.fillWidth: true
                icon: "tailscale"
                title: "Tailscale"
                detail: Sys.Tailscale.up ? Sys.Tailscale.ip : "Off"
                on: Sys.Tailscale.up
                pending: Sys.Tailscale.busy
                onClicked: Sys.Tailscale.toggle()
            }

            Ui.Tile {
                Layout.fillWidth: true
                icon: Sys.Notifications.dnd ? "bell-off" : "bell"
                title: "Do Not Disturb"
                detail: Sys.Notifications.dnd ? "On" : "Off"
                on: Sys.Notifications.dnd
                expandable: true
                onClicked: Sys.Notifications.toggleDnd()
                onExpand: root.state.showSettings("Notifications")
            }

            Ui.Tile {
                Layout.fillWidth: true
                icon: "night-light"
                title: "Night Light"
                detail: Sys.NightLight.mode === "auto" ? Sys.NightLight.running ? "Auto · " + Sys.NightLight.temperature + "K" : "Auto" : Sys.NightLight.running ? Sys.NightLight.target + "K" : "Off"
                on: Sys.NightLight.running
                pending: Sys.NightLight.busy
                expandable: true
                onClicked: Sys.NightLight.toggle(!Sys.NightLight.running)
                onExpand: root.state.showSettings("Display")
            }

            Ui.Tile {
                Layout.fillWidth: true
                icon: "zzz"
                title: "Keep Awake"
                detail: Sys.Idle.inhibited ? "On" : "Off"
                on: Sys.Idle.inhibited
                onClicked: Sys.Idle.toggle()
            }
        }

        Ui.Divider {
            visible: Sys.AirPods.connected
        }

        ColumnLayout {
            Layout.fillWidth: true
            visible: Sys.AirPods.connected
            spacing: Metrics.s3

            Ui.Label {
                Layout.fillWidth: true
                text: Sys.AirPods.link?.name ?? ""
                role: "headline"
                elide: Text.ElideRight
            }

            Ui.PodBattery {
                Layout.fillWidth: true
                battery: Sys.AirPods.battery
            }

            Ui.Segmented {
                Layout.fillWidth: true
                fullWidth: true
                visible: Sys.AirPods.hasNoise
                options: Sys.AirPods.noiseModes.filter(mode => mode.value !== "off")
                current: Sys.AirPods.noise
                onPicked: mode => Sys.AirPods.setNoise(mode)
            }
        }

        Ui.Divider {}

        Ui.SliderRow {
            Layout.fillWidth: true
            icon: Sys.Audio.icon
            iconColor: Sys.Audio.muted ? Theme.textQuaternary : Theme.textSecondary
            iconInteractive: true
            value: Sys.Audio.volume
            caption: Sys.Audio.percent + "%"
            claimsDrag: false
            onIconClicked: Sys.Audio.toggleMute()
            onMoved: level => Sys.Audio.setVolume(level)
        }

        // Keyed on the count, never the array; see docs/quickshell.md.
        Repeater {
            model: Sys.Brightness.devices.length

            Ui.SliderRow {
                id: lamp

                required property int index
                readonly property var device: Sys.Brightness.devices[lamp.index]

                Layout.fillWidth: true
                icon: Sys.Brightness.icon
                minimum: 0.01
                value: lamp.device ? lamp.device.fraction : 0
                caption: (lamp.device ? lamp.device.percent : 0) + "%"
                claimsDrag: false
                onMoved: fraction => {
                    if (lamp.device)
                        Sys.Brightness.set(lamp.device.device, fraction);
                }
            }
        }

        Ui.Divider {}

        RowLayout {
            Layout.fillWidth: true
            spacing: Metrics.s2

            Ui.Button {
                text: "Settings"
                icon: "adjustments"
                onClicked: root.state.showSettings()
            }

            Item {
                Layout.fillWidth: true
            }

            Repeater {
                model: Sys.Host.profileSwitching ? Sys.Power.profiles : []

                Ui.Pressable {
                    id: chip

                    required property var modelData
                    readonly property bool chosen: Sys.Power.profile === chip.modelData.id

                    implicitWidth: Metrics.s6 + Metrics.s1
                    implicitHeight: Metrics.controlHeight
                    active: chip.chosen
                    opacity: chip.chosen && Sys.Power.switching ? Theme.pendingAlpha : 1
                    onClicked: Sys.Power.setProfile(chip.modelData.id)

                    Behavior on opacity {
                        Ui.Anim {}
                    }

                    Ui.Icon {
                        anchors.centerIn: parent
                        name: chip.modelData.icon
                        color: chip.chosen ? Theme.accent : Theme.textTertiary
                    }
                }
            }
        }
    }
}
