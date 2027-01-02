import { useEffect, useRef } from "react";
import { applyRecolor, css, hsvToRgb, rgbToHsv, toHex, type Recolor, type Rgb } from "../vfx/color";

type Props = {
  /** The effect's own colors (before any change). */
  colors: Rgb[];
  recolor: Recolor;
  size?: number;
  /** When given, dragging around the wheel turns every color (sets the hue shift, -180..180). */
  onHue?: (deg: number) => void;
};

/**
 * Where the effect's colors sit on the color wheel, and where the recolor moves them:
 * a ring for each original color, a dot for its new color, and a line between them.
 * Around the angle is the hue, out from the middle is the saturation.
 */
export default function ColorChangeWheel({ colors, recolor, size = 190, onHue }: Props) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const drag = useRef<{ startAngle: number; startHue: number } | null>(null);
  const R = size / 2 - 8;

  // The same color often appears many times: draw each one once.
  const unique = [...new Map(colors.map((c) => [toHex(c), c])).values()].slice(0, 64);

  useEffect(() => {
    const cv = canvas.current;
    if (!cv) return;
    const ctx = cv.getContext("2d")!;
    const img = ctx.createImageData(size, size);
    const c0 = size / 2;
    for (let y = 0; y < size; y++) {
      for (let x = 0; x < size; x++) {
        const dx = x + 0.5 - c0, dy = y + 0.5 - c0, d = Math.hypot(dx, dy);
        const i = (y * size + x) * 4;
        if (d > R) continue;
        const [r, g, b] = hsvToRgb((Math.atan2(dy, dx) * 180) / Math.PI, d / R, 0.55);
        img.data[i] = r;
        img.data[i + 1] = g;
        img.data[i + 2] = b;
        img.data[i + 3] = 255;
      }
    }
    ctx.putImageData(img, 0, 0);

    const at = (c: Rgb) => {
      const [h, s] = rgbToHsv(c);
      const a = (h * Math.PI) / 180;
      return [c0 + Math.cos(a) * s * R, c0 + Math.sin(a) * s * R] as const;
    };
    for (const c of unique) {
      const after = applyRecolor(c, recolor);
      const [x0, y0] = at(c);
      const [x1, y1] = at(after);
      if (Math.hypot(x1 - x0, y1 - y0) > 2) {
        ctx.strokeStyle = "rgba(255,255,255,0.7)";
        ctx.lineWidth = 1.5;
        ctx.beginPath();
        ctx.moveTo(x0, y0);
        ctx.lineTo(x1, y1);
        ctx.stroke();
      }
      // before: a ring in the original color
      ctx.lineWidth = 3;
      ctx.strokeStyle = css(c);
      ctx.beginPath();
      ctx.arc(x0, y0, 6, 0, Math.PI * 2);
      ctx.stroke();
      ctx.lineWidth = 1;
      ctx.strokeStyle = "#000";
      ctx.beginPath();
      ctx.arc(x0, y0, 7.5, 0, Math.PI * 2);
      ctx.stroke();
      // after: a filled dot in the new color
      ctx.fillStyle = css(after);
      ctx.beginPath();
      ctx.arc(x1, y1, 5, 0, Math.PI * 2);
      ctx.fill();
      ctx.strokeStyle = "#fff";
      ctx.stroke();
    }
  }, [size, R, recolor, colors]);

  const angleOf = (e: React.PointerEvent) => {
    const r = e.currentTarget.getBoundingClientRect();
    return (Math.atan2(e.clientY - r.top - r.height / 2, e.clientX - r.left - r.width / 2) * 180) / Math.PI;
  };
  const wrap = (d: number) => ((((d + 180) % 360) + 360) % 360) - 180;
  const hueNow = recolor.mode === "shift" ? recolor.t.hue : 0;

  return (
    <div className="cwheel">
      <canvas
        ref={canvas}
        width={size}
        height={size}
        style={{ cursor: onHue ? "grab" : "default", touchAction: "none" }}
        title={onHue ? "Drag around the wheel to turn every color" : undefined}
        onPointerDown={(e) => {
          if (!onHue) return;
          e.currentTarget.setPointerCapture(e.pointerId);
          drag.current = { startAngle: angleOf(e), startHue: hueNow };
        }}
        onPointerMove={(e) => {
          if (!onHue || !drag.current || e.buttons !== 1) return;
          onHue(Math.round(wrap(drag.current.startHue + angleOf(e) - drag.current.startAngle)));
        }}
        onPointerUp={() => (drag.current = null)}
      />
      <div className="cwheel-legend">
        <span><i className="cw-ring" /> now</span>
        <span><i className="cw-dot" /> after</span>
      </div>
    </div>
  );
}
