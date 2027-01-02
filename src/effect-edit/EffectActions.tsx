// What can be done with the open effect as a whole: put it in an ability, keep it for other mods, delete it.
import { Bookmark, Swords, Trash2 } from "lucide-react";
import { useState } from "react";
import { effectName } from "../effects/list";
import { pictureOf } from "../effects/stills";
import { rowsOf, type Node } from "../effects/tree";
import { toast } from "../lib/toast";
import { deleteEffect, savePiece } from "./api";
import { refusalOf } from "./model";
import NameSheet from "./NameSheet";
import { isMade } from "./slots";

/** Emitters looked at for a picture of all. */
const MOST = 6;

type Props = { root: Node; /** The system the page shows. */ node: Node; /** Another effect is being opened. */ busy: boolean; use: () => void; gone: () => void };

export default function EffectActions({ root, node, busy, use, gone }: Props) {
  const [naming, setNaming] = useState(false);
  const [why, setWhy] = useState<string | null>(null);
  const save = async (name: string) => {
    const shown = rowsOf(node).filter((r) => r.node.found && !r.node.disabled && r.node.draws.length > 0);
    const picture = await pictureOf([...new Set(shown.map((r) => r.node.path))].slice(0, MOST));
    const made = await savePiece(node.path, name, picture);
    setNaming(false);
    toast([`“${name}” is saved on this computer. The library shows it under “My pieces”, in every mod.`, ...made.notes].join(" "));
  };
  return (
    <section className="fxe fxe-foot">
      <div className="fxe-line">
        <button className="fxe-start" disabled={busy} title={node === root ? undefined : effectName(root.path)} onClick={use}>
          <Swords size={15} /> Use for an ability…
        </button>
        <button className="icon-btn" disabled={busy} aria-label={`Save ${node === root ? "the effect" : "this emitter"} as a piece`} title={`Save ${node === root ? "the effect" : "this emitter"} as a piece, to copy into any mod`} onClick={() => setNaming(true)}>
          <Bookmark size={16} />
        </button>
        {isMade(root.path) && (
          <button className="icon-btn" disabled={busy} aria-label="Delete this effect" title="Delete this effect" onClick={() => void deleteEffect(root.path).then(gone, (e) => setWhy(refusalOf(e).said))}>
            <Trash2 size={16} />
          </button>
        )}
      </div>
      {isMade(root.path) && <p className="muted small">You began this effect. No pack holds it until you use it for an ability.</p>}
      {why && (
        <p className="fxe-bad" role="alert">
          {why}
        </p>
      )}
      {naming && <NameSheet title="Save as a piece" text="It is kept on this computer as it looks now, with everything it starts. You find it in the library under “My pieces”, whatever mod is open." start={effectName(node.path)} button="Save" act={save} close={() => setNaming(false)} />}
    </section>
  );
}
