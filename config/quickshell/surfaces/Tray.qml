import QtQuick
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

                Ui.AppIcon {
                    anchors.centerIn: parent
                    size: Metrics.iconLg
                    iconName: String(entry.modelData.icon || "")
                    label: entry.modelData.title || entry.modelData.id || "?"
                }
            }
        }
    }
}
