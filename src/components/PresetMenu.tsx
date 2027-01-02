// Ready-made values for the joints of a part: how it should feel, what kind of thing it is, and your own.
import { useState } from "react";
import { Check, Plus, Trash2 } from "lucide-react";
import Popover from "./Popover";
import { FEELS, KINDS, readMine, writeMine, type Feel, type KindPreset, type Mine, type Profile } from "./physPresets";

export default function PresetMenu({ suggested, disabled, onFeel, onKind, onMine, current }: { suggested?: string; disabled?: boolean; onFeel: (f: Feel) => void; onKind: (k: KindPreset) => void; onMine: (m: Mine) => void; /** What a new preset of your own holds. */ current: () => { profile: Profile } }) {
  return (
    <Popover label="Presets" panel="pa-presets" disabled={disabled} title="Ready-made values for this part">
      {(close) => <Panel suggested={suggested} current={current} onFeel={(f) => (onFeel(f), close())} onKind={(k) => (onKind(k), close())} onMine={(m) => (onMine(m), close())} />}
    </Popover>
  );
}

function Panel({ suggested, onFeel, onKind, onMine, current }: { suggested?: string; onFeel: (f: Feel) => void; onKind: (k: KindPreset) => void; onMine: (m: Mine) => void; current: () => { profile: Profile } }) {
  const [mine, setMine] = useState(readMine);
  const [name, setName] = useState<string | null>(null);
  const [error, setError] = useState("");
  const clean = name?.trim() ?? "";
  const twice = mine.some((m) => m.name.toLowerCase() === clean.toLowerCase());
  const keep = (list: Mine[]) => {
    if (!writeMine(list)) return setError("This PC has no room to keep presets.");
    setError("");
    setName(null);
    setMine(list);
  };
  const fits = KINDS.find((k) => k.id === suggested);
  const kind = (k: KindPreset) => (
    <button key={k.id} className="pick-row" title={k.hint} onClick={() => onKind(k)}>
      <span>{k.name}</span>
      {k.id === suggested && <span className="tag">suits it</span>}
    </button>
  );
  return (
    <>
      <h4 className="pop-h">Feel</h4>
      <div className="chips">
        {FEELS.map((f) => (
          <button key={f.id} className="chip" title={f.hint} onClick={() => onFeel(f)}>
            {f.name}
          </button>
        ))}
      </div>
      {fits && <div className="pa-kinds one">{kind(fits)}</div>}
      <h4 className="pop-h">Yours</h4>
      {mine.map((m, i) => (
        <div key={m.name} className="pa-mine">
          <button className="pick-row" onClick={() => onMine(m)}>
            <span>{m.name}</span>
          </button>
          <button className="icon-btn" title={`Delete the preset ${m.name}`} aria-label={`Delete the preset ${m.name}`} onClick={() => keep(mine.filter((_, k) => k !== i))}>
            <Trash2 size={14} />
          </button>
        </div>
      ))}
      {name === null ? (
        <button className="pick-row" onClick={() => setName("")}>
          <Plus size={15} />
          <span>Save these values as a preset</span>
        </button>
      ) : (
        <form
          className="pa-mine"
          onSubmit={(e) => {
            e.preventDefault();
            if (clean && !twice) keep([{ name: clean, ...current() }, ...mine]);
          }}
        >
          <input autoFocus aria-label="Name of the preset" placeholder="Name" maxLength={48} value={name} onChange={(e) => setName(e.target.value)} />
          <button className="icon-btn" disabled={!clean || twice} title={twice ? "There is one with that name" : "Save the preset"} aria-label="Save the preset">
            <Check size={15} />
          </button>
        </form>
      )}
      {error && <p className="vfx-err small">{error}</p>}
      {(["Hair", "Clothes", "Dangling", "Body parts"] as const).map((cat) => (
        <div key={cat}>
          <h4 className="pop-h">{cat}</h4>
          <div className="pa-kinds">{KINDS.filter((k) => k.cat === cat).map(kind)}</div>
        </div>
      ))}
    </>
  );
}
