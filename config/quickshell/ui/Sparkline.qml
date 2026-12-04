import QtQuick
import qs

Item {
    id: root

    property var samples: []
    property color stroke: Theme.accent

    implicitWidth: 84
    implicitHeight: 22
    visible: samples.length > 1

    onSamplesChanged: plot.requestPaint()
    onStrokeChanged: plot.requestPaint()

    Canvas {
        id: plot
        anchors.fill: parent

        onPaint: {
            const ctx = getContext("2d");
            ctx.reset();

            const points = root.samples;
            if (points.length < 2)
                return;

            let low = points[0];
            let high = points[0];
            for (let i = 1; i < points.length; i++) {
                low = Math.min(low, points[i]);
                high = Math.max(high, points[i]);
            }
            // A flat series sits in the middle rather than amplified into noise.
            const flat = high - low < 0.0001;
            const spread = flat ? 1 : high - low;
            const pad = 3;
            const usableHeight = height - pad * 2;
            const usableWidth = width - pad;

            const at = i => ({
                x: (i / (points.length - 1)) * usableWidth,
                y: flat ? height / 2 : pad + usableHeight - ((points[i] - low) / spread) * usableHeight
            });

            const gradient = ctx.createLinearGradient(0, 0, 0, height);
            gradient.addColorStop(0.0, Theme.withAlpha(root.stroke, 0.24));
            gradient.addColorStop(1.0, Theme.withAlpha(root.stroke, 0.0));

            ctx.beginPath();
            ctx.moveTo(0, height);
            for (let i = 0; i < points.length; i++) {
                const p = at(i);
                ctx.lineTo(p.x, p.y);
            }
            ctx.lineTo(usableWidth, height);
            ctx.closePath();
            ctx.fillStyle = gradient;
            ctx.fill();

            ctx.beginPath();
            for (let i = 0; i < points.length; i++) {
                const p = at(i);
                if (i === 0)
                    ctx.moveTo(p.x, p.y);
                else
                    ctx.lineTo(p.x, p.y);
            }
            ctx.strokeStyle = root.stroke;
            ctx.lineWidth = 1.6;
            ctx.lineJoin = "round";
            ctx.lineCap = "round";
            ctx.stroke();

            const last = at(points.length - 1);
            ctx.beginPath();
            ctx.arc(last.x, last.y, 2.5, 0, Math.PI * 2);
            ctx.fillStyle = root.stroke;
            ctx.fill();
        }
    }
}
