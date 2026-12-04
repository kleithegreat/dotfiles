import QtQuick
import Quickshell.Io

// Process wrapper that runs once per trigger and emits parsed JSON (or failure).
Process {
    id: root

    signal parsed(var data)
    signal failed(int code, string error)

    function trigger() {
        if (!running)
            running = true;
    }

    stdout: StdioCollector {
        onStreamFinished: {
            try {
                root.parsed(JSON.parse(this.text));
            } catch (e) {
                root.failed(-1, String(e));
            }
        }
    }

    stderr: StdioCollector {
        id: failure
    }

    onExited: code => {
        if (code !== 0)
            root.failed(code, failure.text.trim());
    }
}
