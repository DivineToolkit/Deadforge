import { useEffect, useState } from "react";
import { editsRunning, useUndoPeek } from "../lib/undo";
import { Redo2, RotateCcw, Save, Undo2 } from "lucide-react";
import { redoLast, restoreSaved, saveEdits, undoLast, useEditState } from "../lib/edits";

/**
 * Pending changes of the opened mod: Save (Ctrl+S) and Undo (Ctrl+Z), and Restore when a save
 * exists for this mod. Nothing goes into a pak until it is saved.
 */
export default function EditBar({ epoch, opened }: { epoch: number; opened: boolean }) {
  const st = useEditState(epoch);
  const [toast, setToast] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const next = useUndoPeek();
  const say = (t: string) => {
    setToast(t);
    window.setTimeout(() => setToast((cur) => (cur === t ? null : cur)), t.endsWith("…") ? 60000 : Math.max(2600, t.length * 60));
  };
  const save = async () => {
    setBusy(true);
    try {
      const r = await saveEdits();
      // What was set aside is told by the save itself.
      if (!r.set_aside) say(editsRunning() ? "Changes saved, without the one that is not finished" : "Changes saved");
    } catch (e) {
      say(String(e));
    } finally {
      setBusy(false);
    }
  };
  const undo = async (again = false) => {
    try {
      const l = await (again ? redoLast() : undoLast());
      say(l ? `${again ? "Redid" : "Undid"}: ${l}` : again ? "Nothing to redo" : "Nothing to undo");
    } catch (e) {
      say(String(e));
    }
  };
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (!(e.ctrlKey || e.metaKey) || e.altKey) return;
      const t = e.target as HTMLElement | null;
      // In a text box Ctrl+Z is the box's own; sliders, ticks and buttons have none.
      const typing = t && ((t.tagName === "INPUT" && !/^(range|checkbox|radio|button|color|file)$/.test((t as HTMLInputElement).type)) || t.tagName === "TEXTAREA" || t.isContentEditable);
      const k = e.key.toLowerCase();
      if (k === "z" && !e.shiftKey && !typing) {
        e.preventDefault();
        void undo();
      } else if (((k === "z" && e.shiftKey) || k === "y") && !typing) {
        e.preventDefault();
        void undo(true);
      } else if (k === "s" && opened) {
        e.preventDefault();
        void save();
      }
    };
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  });
  useEffect(() => {
    const h = (e: Event) => say(String((e as CustomEvent).detail));
    window.addEventListener("df-toast", h);
    return () => window.removeEventListener("df-toast", h);
  }, []);
  // The Undo and Redo buttons in the bottom bar.
  useEffect(() => {
    const h = (e: Event) => void undo((e as CustomEvent).detail === "redo");
    window.addEventListener("df-do", h);
    return () => window.removeEventListener("df-do", h);
  });
  if (!opened || !st) return toast ? <div className="edit-toast">{toast}</div> : null;
  const canRestore = st.saved && (st.unloaded_save || (st.edits === 0 && !st.dirty));
  const none = !st.edits && !st.dirty;
  return (
    <>
      <div className={"edit-bar" + (st.dirty ? " dirty" : "")}>
        {canRestore && (
          <>
            <span title="You saved changes for this mod before">Saved changes</span>
            <button className={"small-btn" + (st.dirty ? " ghost" : " primary")} disabled={busy} onClick={() => restoreSaved().catch((e) => say(String(e)))}>
              <RotateCcw size={13} /> Restore
            </button>
          </>
        )}
        {(!canRestore || st.dirty) && (
          <>
            <span className="edit-dot" />
            <span title="Every file you changed counts once, however much you changed in it">
              {none ? "No changes yet" : st.edits || !st.dirty ? `${st.edits} file${st.edits === 1 ? "" : "s"} changed` : "Changes"}
              {st.dirty ? " · not saved" : none ? "" : " · saved"}
            </span>
            <button className="small-btn ghost" disabled={!st.undo && !next.undo} title={next.undo && next.undo !== "edit" ? `Undo ${next.undo} (Ctrl+Z)` : st.undo ? `Undo ${st.undo} (Ctrl+Z)` : "Nothing to undo"} onClick={() => undo()}>
              <Undo2 size={13} /> Undo
            </button>
            {next.redo && (
              <button className="small-btn ghost" title="Redo (Ctrl+Y)" onClick={() => undo(true)}>
                <Redo2 size={13} />
              </button>
            )}
            <button className={"small-btn" + (st.dirty ? " primary" : " ghost")} disabled={busy || !st.dirty} title="Save your changes (Ctrl+S). Needed before installing into the game." onClick={save}>
              <Save size={13} /> {st.dirty || none ? "Save" : "Saved"}
            </button>
          </>
        )}
      </div>
      {toast && <div className="edit-toast">{toast}</div>}
    </>
  );
}
