// The edge of a list that is dragged to make it wider. The width is kept.
import { useState, type CSSProperties } from "react";
import { memory, remember } from "../lib/settings";

const STEP = 20;
const clamp = (n: number, [min, max]: [number, number]) => Math.round(Math.min(max, Math.max(min, n)));

/** What the list and its edge need; `name` is what the width is kept under. */
export function usePane(name: string, range: [number, number] = [240, 620]) {
  const [width, setWidth] = useState<number | null>(() => memory().panes?.[name] ?? null);
  const set = (w: number | null, keep: boolean) => {
    const next = w == null ? null : clamp(w, range);
    setWidth(next);
    if (!keep) return;
    const { [name]: _, ...others } = memory().panes ?? {};
    remember({ panes: next == null ? others : { ...others, [name]: next } });
  };
  return {
    pane: { className: "pane" + (width == null ? "" : " paned"), style: (width == null ? {} : { "--pane": `${width}px` }) as CSSProperties },
    grip: <PaneGrip width={width} range={range} set={set} />,
  };
}

function PaneGrip({ width, range, set }: { width: number | null; range: [number, number]; set: (w: number | null, keep: boolean) => void }) {
  const start = (e: React.PointerEvent<HTMLDivElement>) => {
    if (e.button) return;
    e.preventDefault();
    const grip = e.currentTarget;
    const pane = grip.parentElement!;
    const from = pane.offsetWidth;
    // The app may be zoomed: the pointer moves in other pixels than the page has.
    const zoom = pane.getBoundingClientRect().width / from || 1;
    const x = e.clientX;
    let now = from;
    const move = (m: PointerEvent) => set((now = from + (m.clientX - x) / zoom), false);
    const end = () => {
      grip.removeEventListener("pointermove", move);
      grip.removeEventListener("lostpointercapture", end);
      // No wider than it got: the page may have had no more room.
      if (now !== from) set(Math.min(now, pane.offsetWidth), true);
    };
    grip.setPointerCapture(e.pointerId);
    grip.addEventListener("pointermove", move);
    grip.addEventListener("lostpointercapture", end);
  };
  return (
    <div
      className="pane-grip"
      role="separator"
      aria-orientation="vertical"
      aria-label="Width of the list"
      aria-valuemin={range[0]}
      aria-valuemax={range[1]}
      aria-valuenow={width ?? undefined}
      tabIndex={0}
      title="Drag to make the list wider. Double-click for the usual width."
      onPointerDown={start}
      onDoubleClick={() => set(null, true)}
      onKeyDown={(e) => {
        const by = e.key === "ArrowRight" ? STEP : e.key === "ArrowLeft" ? -STEP : 0;
        if (!by) return;
        e.preventDefault();
        set(e.currentTarget.parentElement!.offsetWidth + by, true);
      }}
    />
  );
}
