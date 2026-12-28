// Where an effect of the mod may have a name of its own: one that the game itself starts from the ability data.
import { Loader2 } from "lucide-react";
import { useEffect, useState } from "react";
import { codeWords } from "../effects/list";
import { editCall } from "../lib/editCall";
import { placeLabels, previewText, refusedText, type Preview } from "../lib/preview";
import { toast } from "../lib/toast";

type Props = { path: string; edits: number; names: Map<string, string | null>; busy: boolean; open: (path: string) => void };

export default function AbilityEffect({ path, edits, names, busy, open }: Props) {
  const [previews, setPreviews] = useState<Preview[]>([]);
  const [chosen, setChosen] = useState("");
  const [fault, setFault] = useState<string | null>(null);
  const [working, setWorking] = useState<string | null>(null);
  useEffect(() => {
    let here = true;
    editCall("ability_previews", { effect: path }).then(
      (p) => here && setPreviews(p),
      () => here && setPreviews([]),
    );
    return () => void (here = false);
  }, [path, edits]);

  async function put(p: Preview) {
    setWorking(p.changed ? "Giving the ability the game's effect again…" : "Copying the effect and putting its name into the ability data…");
    setFault(null);
    const { ability, field } = p;
    try {
      const r = await editCall(p.changed ? "ability_effect_set" : "ability_effect_own", { ability, field });
      // This control is built anew for the file that opens, so what is said must outlive it.
      if (r.notes.length) toast(r.notes.join(" "));
      open(r.path);
    } catch (e) {
      setFault(typeof e === "object" && e && "said" in e ? String(e.said) : String(e));
    }
    setWorking(null);
  }

  if (!previews.length && !fault) return null;
  const places = placeLabels(previews, (a) => names.get(a) || codeWords(a));
  const refused = refusedText(previews);
  const one = refused ? undefined : (places.find((x) => x.id === chosen) ?? places[0]);
  return (
    <section>
      <h3>In the ability data</h3>
      {one && places.length > 1 && (
        <select aria-label="Which ability" value={one.id} disabled={!!working} onChange={(e) => setChosen(e.target.value)}>
          {places.map((x) => (
            <option key={x.id} value={x.id}>
              {x.label}
            </option>
          ))}
        </select>
      )}
      {one && (
        <>
          <p className="muted small">{previewText(one.place, one.label, places.length)}</p>
          <button disabled={busy || !!working} onClick={() => void put(one.place)}>
            {one.place.changed ? "Use the game's effect again" : "Give it a copy of its own"}
          </button>
        </>
      )}
      {refused && <p className="muted small">{refused}</p>}
      {working && (
        <p className="small" role="status">
          <Loader2 size={14} className="spin" /> {working}
        </p>
      )}
      {fault && <p className="small">{fault}</p>}
    </section>
  );
}
