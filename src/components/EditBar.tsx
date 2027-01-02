import { useEffect, useRef, useState } from "react";
import { editsRunning, useUndoPeek } from "../lib/undo";
import { Check, Redo2, RotateCcw, Save, Undo2 } from "lucide-react";
import { redoLast, restoreSaved, saveEdits, undoLast, useEditState } from "../lib/edits";

/**
 * Pending changes of the opened mod: Save (Ctrl+S) and Undo (Ctrl+Z), and Restore when a save
 * exists for this mod. Nothing goes into a pak until it is saved.
 */
export default function EditBar({ epoch, opened }: { epoch: number; opened: boolean }) {
  const st = useEditState(epoch);
  const [toast, setToast] = useState<string | null>(null);
  // The middle of the page, beside the sidebar.
  const [mid, setMid] = useState<number>();
  const [busy, setBusy] = useState(false);
  const next = useUndoPeek();
  const say = (t: string) => {
    const page = document.querySelector(".content")?.getBoundingClientRect();
    setMid(page && page.left + page.width / 2);
    setToast(t);
    window.setTimeout(() => setToast((cur) => (cur === t ? null : cur)), t.endsWith("…") ? 60000 : Math.max(2600, t.length * 60));
  };
  // Ctrl+S is pressed again, or held, while the first one still asks or writes.
  const saving = useRef(false);
  const save = async () => {
    if (saving.current) return;
    saving.current = true;
    setBusy(true);
    try {
      const r = await saveEdits();
      // What was set aside is told by the save itself.
      if (!r.set_aside) say(editsRunning() ? "Changes saved, without the one that is not finished" : "Changes saved");
    } catch (e) {
      say(String(e));
    } finally {
      saving.current = false;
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
        if (!e.repeat) void save();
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
  const said = toast && (
    <div className="edit-toast" role="status" style={{ left: mid }}>
      {toast}
    </div>
  );
  if (!opened || !st) return said || null;
  const canRestore = st.saved && (st.unloaded_save || (st.edits === 0 && !st.dirty));
  const none = !st.edits && !st.dirty;
  const files = `${st.edits} file${st.edits === 1 ? "" : "s"} changed`;
  const what = (of: string | null, back: string | null) => (of && of !== "edit" ? of : back);
  return (
    <>
      <div className={"edit-bar" + (st.dirty ? " dirty" : "")}>
        <button className="icon-btn" disabled={!st.undo && !next.undo} title={st.undo || next.undo ? `Undo ${what(next.undo, st.undo) ?? ""} (Ctrl+Z)` : "Nothing to undo"} aria-label="Undo" onClick={() => undo()}>
          <Undo2 size={16} />
        </button>
        <button className="icon-btn" disabled={!next.redo} title={next.redo ? "Redo (Ctrl+Y)" : "Nothing to redo"} aria-label="Redo" onClick={() => undo(true)}>
          <Redo2 size={16} />
        </button>
        {canRestore && (
          <button className="edit-restore" disabled={busy} title="You saved changes for this mod before" onClick={() => restoreSaved().catch((e) => say(String(e)))}>
            <RotateCcw size={14} /> <span>Restore saved changes</span>
          </button>
        )}
        {!none && (
          <span className="edit-state" title="Every file you changed counts once, however much you changed in it">
            <span className="edit-dot" />
            <span>{st.edits || !st.dirty ? files : "Changes"}</span>
          </span>
        )}
        {!none && (
          <button className={st.dirty ? "edit-save" : "edit-save ghost"} disabled={busy || !st.dirty} title="Save your changes (Ctrl+S). They have to be saved before they go into the game." onClick={save}>
            {st.dirty ? <Save size={14} /> : <Check size={14} />} <span>{st.dirty ? "Save" : "Saved"}</span>
          </button>
        )}
      </div>
      {said}
    </>
  );
}
