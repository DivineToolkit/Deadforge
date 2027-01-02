import { useEffect, useRef } from "react";
import { Search, X } from "lucide-react";
import "./group-list.css";

/** A search box with a button to empty it. Ctrl+F goes to it while its page is shown, and Down goes on to the list below. */
export default function FindBox({ value, onChange, label, placeholder, title, shortcut = false }: { value: string; onChange: (s: string) => void; label: string; placeholder: string; title?: string; shortcut?: boolean }) {
  const box = useRef<HTMLInputElement>(null);
  useEffect(() => {
    if (!shortcut) return;
    const key = (e: KeyboardEvent) => {
      // A hidden page has no boxes.
      if (!(e.ctrlKey || e.metaKey) || e.altKey || e.shiftKey || e.key.toLowerCase() !== "f" || !box.current?.getClientRects().length) return;
      e.preventDefault();
      box.current.focus();
      box.current.select();
    };
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  }, [shortcut]);
  return (
    <div className="find" title={title}>
      <Search size={15} aria-hidden />
      <input
        ref={box}
        aria-label={label}
        placeholder={placeholder + (shortcut ? " (Ctrl+F)" : "")}
        value={value}
        onChange={(e) => onChange(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Escape" && value) {
            e.stopPropagation();
            onChange("");
          }
          if (e.key === "ArrowDown") {
            e.preventDefault();
            e.currentTarget.closest("aside, .efx-list")?.querySelector<HTMLElement>("[role=tree]")?.focus();
          }
        }}
      />
      {value && (
        <button aria-label="Clear the search" title="Clear (Esc)" onClick={() => (onChange(""), box.current?.focus())}>
          <X size={14} />
        </button>
      )}
    </div>
  );
}
