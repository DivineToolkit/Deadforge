// The effect file being edited, kept as the backend has it.
import { useCallback, useEffect, useRef, useState } from "react";
import { applyEdit, openEdit, readSettings } from "./api";
import { refusalOf, type At, type Doc, type Op, type Refusal, type Setting } from "./model";

export type Edit = {
  doc: Doc | null;
  /** Why the file cannot be edited at all. */
  fault: Refusal | null;
  /** Why the last change was not made, for changes that no field shows. */
  refused: Refusal | null;
  notes: string[];
  forget: () => void;
  read: (at: At) => Promise<Setting[]>;
  /** One undo step. Gives the refusal, if any. `tell` gets the notes instead of the panel. */
  apply: (label: string, ops: Op[], shownThere?: boolean, tell?: (notes: string[]) => void) => Promise<Refusal | null>;
};

/** `version` changes with every edit made anywhere. */
export function useEdit(path: string, version: string): Edit {
  const [doc, setDoc] = useState<Doc | null>(null);
  const [fault, setFault] = useState<Refusal | null>(null);
  const [refused, setRefused] = useState<Refusal | null>(null);
  const [notes, setNotes] = useState<string[]>([]);
  // Only the answer to the last question counts.
  const turn = useRef(0);
  const load = useCallback(async () => {
    const mine = ++turn.current;
    try {
      const d = await openEdit(path);
      if (mine === turn.current) (setDoc(d), setFault(null));
    } catch (e) {
      if (mine === turn.current) (setDoc(null), setFault(refusalOf(e)));
    }
  }, [path]);
  useEffect(() => void load(), [load, version]);
  useEffect(() => {
    setRefused(null);
    setNotes([]);
    return () => void turn.current++;
  }, [path]);

  const read = useCallback((at: At) => readSettings(path, at), [path]);
  const forget = useCallback(() => (setRefused(null), setNotes([])), []);
  const apply = useCallback(
    async (label: string, ops: Op[], shownThere = false, tell: (notes: string[]) => void = setNotes) => {
      const mine = ++turn.current;
      try {
        const r = await applyEdit(path, label, ops);
        if (mine === turn.current) setDoc(r.effect);
        tell(r.notes);
        setRefused(null);
        return null;
      } catch (e) {
        const why = refusalOf(e);
        if (!shownThere) setRefused(why);
        void load();
        return why;
      }
    },
    [path, load],
  );
  // Never the file of another path while the next one loads.
  return { doc: doc?.path === path ? doc : null, fault, refused, notes, forget, read, apply };
}
