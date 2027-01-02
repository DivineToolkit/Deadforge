// Asks for a name.
import { useEffect, useState, type ReactNode } from "react";
import { useFocusBack } from "../lib/dialog";
import { refusalOf } from "./model";

type Props = { title: string; text: string; start?: string; button: string; picture?: ReactNode; act: (name: string) => Promise<void>; close: () => void };

export default function NameSheet({ title, text, start = "", button, picture, act, close }: Props) {
  useFocusBack();
  const [name, setName] = useState(start);
  const [why, setWhy] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    const key = (e: KeyboardEvent) => e.key === "Escape" && (e.stopPropagation(), close());
    window.addEventListener("keydown", key, true);
    return () => window.removeEventListener("keydown", key, true);
  }, [close]);
  const go = async () => {
    setBusy(true);
    setWhy(null);
    try {
      await act(name.trim());
    } catch (e) {
      setWhy(refusalOf(e).said);
      setBusy(false);
    }
  };
  return (
    <div className="ask-dim" onPointerDown={(e) => e.target === e.currentTarget && close()}>
      <form
        className="ask-card"
        role="dialog"
        aria-label={title}
        onSubmit={(e) => {
          e.preventDefault();
          if (name.trim() && !busy) void go();
        }}
      >
        <h3>{title}</h3>
        <p>{text}</p>
        {picture}
        <input className="fxe-name" aria-label="Name" placeholder="Name" maxLength={60} value={name} disabled={busy} autoFocus onFocus={(e) => e.target.select()} onChange={(e) => setName(e.target.value)} />
        {why && (
          <p className="fxe-bad" role="alert">
            {why}
          </p>
        )}
        <div className="ask-row">
          <button type="button" className="ghost" disabled={busy} onClick={close}>
            Cancel
          </button>
          <button className="primary" disabled={!name.trim() || busy}>
            {button}
          </button>
        </div>
      </form>
    </div>
  );
}
