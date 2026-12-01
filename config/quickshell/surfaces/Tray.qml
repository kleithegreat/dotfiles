import QtQuick
import Quickshell
import Quickshell.Services.SystemTray
import qs
import qs.ui as Ui

Drawer {
    id: root

    required property ShellState state

    readonly property int cell: Metrics.rowHeight

    shown: state.isOpen("tray")
    panelWidth: icons.implicitWidth + Metrics.panelInset * 2
    contentHeight: icons.implicitHeight

    Grid {
        id: icons
        anchors.horizontalCenter: parent.horizontalCenter
        columns: Math.max(1, Math.min(SystemTray.items.values.length, 6))
        spacing: Metrics.s1

        Repeater {
            model: SystemTray.items

            Ui.Pressable {
                id: entry

                required property SystemTrayItem modelData

                implicitWidth: root.cell
                implicitHeight: root.cell
                radius: Metrics.rControl
                acceptedButtons: Qt.LeftButton | Qt.RightButton
                pressScale: 0.9

                // The menu grows from this icon, out of the drawer that held it.
                function present() {
                    root.state.openMenu(entry.modelData.menu, entry.mapToItem(null, entry.width / 2, 0).x);
                }

                onClicked: {
                    if (entry.modelData.onlyMenu) {
                        entry.present();
                        return;
                    }
                    entry.modelData.activate();
                    root.state.close();
                }
                onRightClicked: entry.present()

                // Image.status reports Ready for the theme's magenta placeholder; look the name up first.
                readonly property bool resolvable: {
                    const source = String(entry.modelData.icon || "");
                    if (source === "")
                        return false;
                    const themed = source.match(/^image:\/\/icon\/([^?]+)/);
                    if (!themed)
                        return true;
                    return Quickshell.iconPath(decodeURIComponent(themed[1]), true) !== "";
                }

                Image {
                    id: art
                    anchors.centerIn: parent
                    width: Metrics.iconLg
                    height: Metrics.iconLg
                    source: entry.resolvable ? entry.modelData.icon : ""
                    sourceSize.width: Math.round(Metrics.iconLg * Screen.devicePixelRatio)
                    sourceSize.height: Math.round(Metrics.iconLg * Screen.devicePixelRatio)
                    fillMode: Image.PreserveAspectFit
                    smooth: true
                    visible: entry.resolvable && status === Image.Ready
                }

                Rectangle {
                    anchors.centerIn: parent
                    width: Metrics.iconLg
                    height: Metrics.iconLg
                    radius: 4
                    color: Theme.fillActive
                    visible: !art.visible
                    antialiasing: true

                    Ui.Label {
                        anchors.centerIn: parent
                        text: (entry.modelData.title || entry.modelData.id || "?").charAt(0).toUpperCase()
                        role: "caption"
                        font.weight: Theme.weightSemi
                        color: Theme.textSecondary
                    }
                }
            }
        }
    }
}
