// The one place where an effect of the mod may have a name of its own: the preview that an ability names in its data.
import { useEffect, useState } from "react";
import { invoke } from "../lib/edits";
import { previewText, type Preview } from "../lib/preview";
import { toast } from "../lib/toast";

type Props = { path: string; edits: number; names: Map<string, string | null>; busy: boolean; open: (path: string) => void };

export default function AbilityEffect({ path, edits, names, busy, open }: Props) {
  const [previews, setPreviews] = useState<Preview[]>([]);
  const [fault, setFault] = useState<string | null>(null);
  const [working, setWorking] = useState(false);
  useEffect(() => {
    let here = true;
    invoke<Preview[]>("ability_previews", { effect: path }).then(
      (p) => here && setPreviews(p),
      () => here && setPreviews([]),
    );
    return () => void (here = false);
  }, [path, edits]);

  async function put(p: Preview) {
    setWorking(true);
    setFault(null);
    const { ability, field } = p;
    try {
      const r = await invoke<{ path: string; notes: string[] }>(p.changed ? "ability_effect_set" : "ability_effect_own", { ability, field });
      // This control is built anew for the file that opens, so what is said must outlive it.
      if (r.notes.length) toast(r.notes.join(" "));
      open(r.path);
    } catch (e) {
      setFault(typeof e === "object" && e && "said" in e ? String(e.said) : String(e));
    }
    setWorking(false);
  }

  if (!previews.length && !fault) return null;
  return (
    <section>
      <h3>Preview of an ability</h3>
      {previews.map((p) => (
        <div key={`${p.ability} ${p.field}`}>
          <p className="muted small">{previewText(p, names.get(p.ability) || p.ability, new Set(previews.map((x) => x.ability)).size)}</p>
          <button disabled={busy || working} onClick={() => void put(p)}>
            {p.changed ? "Use the game's effect again" : "Give it a copy of its own"}
          </button>
        </div>
      ))}
      {fault && <p className="small">{fault}</p>}
    </section>
  );
}
