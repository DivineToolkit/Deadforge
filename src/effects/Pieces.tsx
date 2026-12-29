// The emitters and effects a creator saved on this computer, in the library.
import { useEffect, useState } from "react";
import { ask } from "../lib/ask";
import { deletePiece, listPieces } from "../effect-edit/api";
import type { Piece, Taken } from "../effect-edit/taken";
import { effectName } from "./list";
import { Picture } from "./Still";

const day = (at: number) => new Date(at * 1000).toLocaleDateString("en", { day: "numeric", month: "short", year: "numeric" });

export default function Pieces({ into, take }: { into: string | null; take: (t: Taken) => void }) {
  const [all, setAll] = useState<Piece[] | null>(null);
  const [fault, setFault] = useState<string | null>(null);
  const [id, setId] = useState<string | null>(null);
  const read = () => void listPieces().then(setAll, (e) => setFault(String(e)));
  useEffect(() => void read(), []);
  const now = all?.find((p) => p.id === id);
  const remove = async (p: Piece) => {
    const answer = await ask({
      title: `Delete “${p.name}”?`,
      text: "It is deleted from this computer, and undo does not bring it back. Mods that have a copy of it keep that.",
      choices: [
        { id: "drop", label: "Delete", primary: true },
        { id: "keep", label: "Cancel" },
      ],
    });
    if (answer !== "drop") return;
    await deletePiece(p.id).then(() => setFault(null), (e) => setFault(String(e)));
    read();
  };
  return (
    <div className="efx-lib-body">
      <div className="efx-lib-tiles efx-lib-pieces" role="listbox" aria-label="My pieces">
        {fault && <p className="efx-none vfx-err">{fault}</p>}
        {all?.length === 0 && <p className="efx-none muted">Nothing saved yet. Open an effect or one of its emitters and choose “Save as a piece” on the right. You can then use it in any mod.</p>}
        {all?.map((p) => (
          <button key={p.id} role="option" aria-selected={p.id === id} className={"efx-tile" + (p.id === id ? " on" : "")} onClick={() => setId(p.id)}>
            <Picture url={p.picture} className="of-tile" />
            <b>{p.name}</b>
            <span className="muted">{p.fault ? "Cannot be read" : p.files.length === 1 ? "1 emitter" : `${p.files.length} emitters`}</span>
          </button>
        ))}
      </div>
      {now && (
        <aside className="efx-lib-one" aria-label="The chosen piece">
          <Picture url={now.picture} className="of-one" />
          <h2>{now.name}</h2>
          <p className="muted">Saved {day(now.at)}.</p>
          {now.fault ? (
            <p className="vfx-err">{now.fault}</p>
          ) : (
            <button className="primary" disabled={!into} title={into ? undefined : "Open an effect first"} onClick={() => take({ path: now.files[0], piece: now })}>
              Copy into {into ? `“${into}”` : "my effect"}
            </button>
          )}
          <button className="ghost" onClick={() => void remove(now)}>
            Delete it
          </button>
          {now.files.length > 0 && <h3>Made of</h3>}
          <ul>
            {now.files.map((f) => (
              <li key={f}>{effectName(f)}</li>
            ))}
          </ul>
        </aside>
      )}
    </div>
  );
}
