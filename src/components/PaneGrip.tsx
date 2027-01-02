// The edge of a list that is dragged to make it wider, or of a panel at the bottom that is dragged up. The size is kept.
import { useState, type CSSProperties } from "react";
import { flushSync } from "react-dom";
import { memory, remember } from "../lib/settings";

const STEP = 20;
const clamp = (n: number, [min, max]: [number, number]) => Math.round(Math.min(max, Math.max(min, n)));

/** What the list and its edge need; `name` is what the size is kept under. `up`: a panel at the bottom, by its height. */
export function usePane(name: string, range: [number, number] = [240, 620], up = false) {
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
    grip: <PaneGrip width={width} range={range} set={set} up={up} />,
  };
}

function PaneGrip({ width, range, set, up }: { width: number | null; range: [number, number]; set: (w: number | null, keep: boolean) => void; up: boolean }) {
  const sizeOf = (el: HTMLElement) => (up ? el.offsetHeight : el.offsetWidth);
  /** Keeps the size the panel got: the page may have had no more room. */
  const keep = (size: number, pane: HTMLElement) => {
    flushSync(() => set(size, false));
    set(Math.min(size, sizeOf(pane)), true);
  };
  const start = (e: React.PointerEvent<HTMLDivElement>) => {
    if (e.button) return;
    e.preventDefault();
    const grip = e.currentTarget;
    const pane = grip.parentElement!;
    const from = sizeOf(pane);
    // The app may be zoomed: the pointer moves in other pixels than the page has.
    const box = pane.getBoundingClientRect();
    const zoom = (up ? box.height : box.width) / from || 1;
    const at = up ? e.clientY : e.clientX;
    let now = from;
    const move = (m: PointerEvent) => set((now = from + (up ? at - m.clientY : m.clientX - at) / zoom), false);
    const end = () => {
      grip.removeEventListener("pointermove", move);
      grip.removeEventListener("lostpointercapture", end);
      if (now !== from) keep(now, pane);
    };
    grip.setPointerCapture(e.pointerId);
    grip.addEventListener("pointermove", move);
    grip.addEventListener("lostpointercapture", end);
  };
  return (
    <div
      className={"pane-grip" + (up ? " up" : "")}
      role="separator"
      aria-orientation={up ? "horizontal" : "vertical"}
      aria-label={up ? "Height of the panel" : "Width of the list"}
      aria-valuemin={range[0]}
      aria-valuemax={range[1]}
      aria-valuenow={width ?? undefined}
      tabIndex={0}
      title={up ? "Drag to make the panel taller. Double-click for the usual height." : "Drag to make the list wider. Double-click for the usual width."}
      onPointerDown={start}
      onDoubleClick={() => set(null, true)}
      onKeyDown={(e) => {
        const by = e.key === (up ? "ArrowUp" : "ArrowRight") ? STEP : e.key === (up ? "ArrowDown" : "ArrowLeft") ? -STEP : 0;
        if (!by) return;
        e.preventDefault();
        const pane = e.currentTarget.parentElement!;
        keep(sizeOf(pane) + by, pane);
      }}
    />
  );
}
