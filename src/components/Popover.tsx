import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { ChevronDown } from "lucide-react";

/**
 * A button that opens a small panel under it, for what a page needs now and then but not all the time.
 * A click or the focus going elsewhere, or Escape, closes it. `count` marks that something in it is on.
 */
export default function Popover({ label, children, className = "", panel = "", title, count = 0, disabled, bare }: { label: ReactNode; children: ReactNode | ((close: () => void) => ReactNode); className?: string; /** Class of the panel. */ panel?: string; title?: string; count?: number; disabled?: boolean; /** No arrow on the button. */ bare?: boolean }) {
  const [open, setOpen] = useState(false);
  const [side, setSide] = useState({ right: false, up: false, max: 0 });
  const box = useRef<HTMLDivElement>(null);
  const body = useRef<HTMLDivElement>(null);
  const close = () => setOpen(false);
  useLayoutEffect(() => {
    if (!open || !box.current || !body.current) return;
    const at = box.current.getBoundingClientRect();
    const w = body.current.offsetWidth;
    const below = window.innerHeight - at.bottom - 16;
    const up = below < 240 && at.top > below;
    setSide({ right: at.left + w > window.innerWidth - 12, up, max: up ? at.top - 16 : below });
  }, [open]);
  useEffect(() => {
    if (!open) return;
    const down = (e: Event) => !box.current?.contains(e.target as Node) && close();
    const key = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.stopPropagation();
      close();
      box.current?.querySelector("button")?.focus();
    };
    window.addEventListener("mousedown", down, true);
    window.addEventListener("focusin", down);
    window.addEventListener("keydown", key, true);
    return () => {
      window.removeEventListener("mousedown", down, true);
      window.removeEventListener("focusin", down);
      window.removeEventListener("keydown", key, true);
    };
  }, [open]);
  return (
    <div className={"pop" + (open ? " open" : "")} ref={box}>
      <button type="button" className={"pop-btn " + className + (count ? " some" : "")} title={title} disabled={disabled} aria-expanded={open} aria-haspopup="dialog" onClick={() => setOpen((o) => !o)}>
        {label}
        {count > 0 && <span className="count-pill">{count}</span>}
        {!bare && <ChevronDown size={14} className="pop-chev" />}
      </button>
      {open && (
        <div ref={body} className={"pop-panel " + panel + (side.right ? " right" : "") + (side.up ? " up" : "")} style={side.max ? { maxHeight: side.max } : undefined} role="dialog">
          {typeof children === "function" ? children(close) : children}
        </div>
      )}
    </div>
  );
}
