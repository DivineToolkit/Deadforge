import { useEffect, useLayoutEffect, useRef, useState } from "react";
import type { LucideIcon } from "lucide-react";

export type MenuItem = { label: string; icon?: LucideIcon; run: () => void; off?: boolean; danger?: boolean; keys?: string } | "line" | { title: string };
/** `over` is the top of the button the menu belongs to: with no room below, it opens above it. */
type At = { x: number; y: number; over?: number; items: MenuItem[] };

let show: ((m: At | null) => void) | null = null;
/** The button whose menu is open. */
let opener: HTMLElement | null = null;
/** What had the keyboard before the menu took it. */
let before: HTMLElement | null = null;
const giveBack = () => before?.isConnected && before.focus({ preventScroll: true });

/** A right click opens the menu where the mouse is, a button (by mouse or keyboard) below itself. */
export function openMenu(e: React.MouseEvent, items: MenuItem[]) {
  e.preventDefault();
  e.stopPropagation();
  const button = e.type === "click" && e.currentTarget instanceof HTMLButtonElement ? e.currentTarget : null;
  // The same button again closes it.
  if (button && button === opener) return show?.(null);
  opener = button;
  const here = document.activeElement;
  if (!here?.closest(".ctx")) before = button ?? (here instanceof HTMLElement && here !== document.body ? here : null);
  const r = button?.getBoundingClientRect();
  show?.(r ? { x: r.left, y: r.bottom + 4, over: r.top - 4, items } : { x: e.clientX, y: e.clientY, items });
}

/** The one menu of the window (mounted once). */
export default function ContextMenu() {
  const [m, setM] = useState<At | null>(null);
  const [pos, setPos] = useState({ left: 0, top: 0 });
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    show = setM;
    return () => void (show = null);
  }, []);
  useLayoutEffect(() => {
    if (!m || !box.current) return;
    const z = Number(getComputedStyle(document.documentElement).zoom) || 1;
    const w = box.current.offsetWidth + 8;
    const h = box.current.offsetHeight + 8;
    const low = window.innerHeight / z - h;
    const above = m.over !== undefined && m.y / z > low ? m.over / z - h + 8 : low;
    setPos({ left: Math.max(4, Math.min(m.x / z, window.innerWidth / z - w)), top: Math.max(4, Math.min(m.y / z, above)) });
    box.current.querySelector<HTMLButtonElement>("button:not(:disabled)")?.focus({ preventScroll: true });
  }, [m]);
  useEffect(() => {
    if (!m) return void (opener = null);
    const close = () => setM(null);
    const down = (e: Event) => !box.current?.contains(e.target as Node) && !(e.type === "mousedown" && opener?.contains(e.target as Node)) && close();
    const key = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        giveBack();
        close();
      }
      if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
      e.preventDefault();
      const all = [...(box.current?.querySelectorAll<HTMLButtonElement>("button:not(:disabled)") ?? [])];
      const i = all.indexOf(document.activeElement as HTMLButtonElement);
      all[(i + (e.key === "ArrowDown" ? 1 : all.length - 1)) % all.length]?.focus();
    };
    window.addEventListener("mousedown", down, true);
    window.addEventListener("wheel", down, true);
    window.addEventListener("resize", close);
    window.addEventListener("blur", close);
    window.addEventListener("keydown", key);
    return () => {
      window.removeEventListener("mousedown", down, true);
      window.removeEventListener("wheel", down, true);
      window.removeEventListener("resize", close);
      window.removeEventListener("blur", close);
      window.removeEventListener("keydown", key);
    };
  }, [m]);
  if (!m) return null;
  return (
    <div className="ctx" ref={box} style={pos} role="menu" onContextMenu={(e) => e.preventDefault()}>
      {m.items.map((it, i) =>
        it === "line" ? (
          <hr key={i} />
        ) : "title" in it ? (
          <div key={i} className="ctx-title" title={it.title}>
            {it.title}
          </div>
        ) : (
          <button
            key={i}
            role="menuitem"
            disabled={it.off}
            className={it.danger ? "danger" : ""}
            onClick={() => {
              giveBack();
              setM(null);
              it.run();
            }}
          >
            {it.icon ? <it.icon size={14} /> : <span />}
            <span>{it.label}</span>
            {it.keys && <kbd>{it.keys}</kbd>}
          </button>
        ),
      )}
    </div>
  );
}
