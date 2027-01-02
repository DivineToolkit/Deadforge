// The emitters, operators and renderers of one system: what each does, how it is set, and the effect without it.
import { useState } from "react";
import { ChevronRight, Power, Search } from "lucide-react";
import type { Off } from "./api";
import { isNamed, plainName, plainWhat } from "./classes";
import { SeenButtons } from "./EffectTree";
import type { EffectInfo, Part, PartState } from "./info";
import Settings, { textureFacts, type Textures } from "./PartSettings";
import type { Shown } from "./shown";
import TextureThumb from "./TextureThumb";

export const STATE: Record<PartState, { text: string; tag: string; hint: string }> = {
  exact: { text: "exact", tag: "ok", hint: "Runs by the game's own rules" },
  about: { text: "about right", tag: "warn", hint: "Runs, with the difference named below" },
  unsure: { text: "not compared", tag: "warn", hint: "Runs by a rule read from the game, but the result was not compared with it" },
  missing: { text: "missing", tag: "bad", hint: "The preview does not run this yet" },
  off: { text: "not run", tag: "", hint: "The game does not run it either" },
};

/** Starts with a capital, unless it starts with the name of a field. */
export const sentence = (s: string) => (s.startsWith("m_") ? s : s[0].toUpperCase() + s.slice(1));

const RENDERERS = "m_Renderers";

type Edit = { off: Off[]; setOff: (off: Off[]) => void; shown: Shown; setShown: (s: Shown) => void };

function PartRow({ part, list, info, edit, find }: { part: Part; list: string; info: EffectInfo; edit: Edit; find: (cls: string) => void }) {
  const [open, setOpen] = useState(false);
  const state = STATE[part.state];
  const runs = part.state !== "missing" && part.state !== "off";
  const isOff = edit.off.some((o) => o.list === list && o.index === part.index);
  const drawer = list === RENDERERS ? info.renderers.find((r) => r.index === part.index) : undefined;
  const pictures = [...new Set(drawer?.textures.flatMap((t) => (t.texture == null ? [] : [t.texture])).concat([drawer.relief?.texture ?? [], drawer.motion?.texture ?? []].flat()))];
  const textures: Textures = { session: info.session, list: info.textures };
  const name = plainName(part.class);
  const what = plainWhat(part.class);
  return (
    <li className={`efx-part ${part.state}${isOff ? " gone" : ""}`}>
      <div className="efx-part-head">
        <button className="efx-open" aria-expanded={open} title={part.class} onClick={() => setOpen(!open)}>
          <ChevronRight size={14} />
          <span>
            <b>{name}</b>
            {what && <span className="efx-what">{what}</span>}
          </span>
        </button>
        <span className="efx-part-acts">
          {(isOff || part.state !== "exact") && (
            <span className={"tag " + (isOff ? "" : state.tag)} title={isOff ? "You turned it off here" : state.hint}>
              {isOff ? "off here" : state.text}
            </span>
          )}
          {info.session != null && runs && (
            <span>
              {drawer && <SeenButtons shown={edit.shown} set={edit.setShown} at={String(part.index)} name={name} />}
              <button
                className={"efx-mini" + (isOff ? " on" : "")}
                aria-pressed={isOff}
                aria-label={`Play without ${name}`}
                title={isOff ? "Turn it on again" : "Play without it. Only here: your mod stays as it is."}
                onClick={() => edit.setOff(isOff ? edit.off.filter((o) => o.list !== list || o.index !== part.index) : [...edit.off, { system: 0, list, index: part.index }])}
              >
                <Power size={15} />
              </button>
            </span>
          )}
        </span>
      </div>
      {pictures.length > 0 && (
        <ul className="efx-pictures">
          {pictures.map((i) => (
            <li key={i}>
              <TextureThumb session={info.session} index={i} info={info.textures[i]} />
              <span title={info.textures[i].name}>
                {info.textures[i].name.split("/").pop()?.replace(/\.vtex_c$/, "")}
                <span className="muted">{textureFacts(info.textures[i])}</span>
              </span>
            </li>
          ))}
        </ul>
      )}
      {part.runs !== "always" && <span className="efx-reason">{part.runs === "after" ? "Runs only after the effect is told to end." : "Runs only until the effect is told to end."}</span>}
      {part.reasons.map((r) => (
        <span className="efx-reason" key={r}>
          {sentence(r)}
        </span>
      ))}
      {open && (
        <div className="efx-inside">
          {isNamed(part.class) && <span className="efx-class">{part.class}</span>}
          <Settings settings={part.settings} textures={textures} />
          <button className="small-btn" onClick={() => find(part.class)}>
            <Search size={12} /> Effects that use this
          </button>
        </div>
      )}
    </li>
  );
}

export default function EffectParts({ info, note, edit, find }: { info: EffectInfo; /** What makes the whole look otherwise than in the game. */ note: string | null; edit: Edit; find: (cls: string) => void }) {
  return (
    <>
      {note && <p className="muted small">{note}</p>}
      {info.lists
        .filter((l) => l.parts.length > 0)
        .map((l) => (
          <section key={l.key}>
            <h3>
              {l.name} <span className="muted">{l.parts.length}</span>
            </h3>
            <ul>
              {l.parts.map((p) => (
                <PartRow key={p.index} part={p} list={l.key} info={info} edit={edit} find={find} />
              ))}
            </ul>
          </section>
        ))}
    </>
  );
}
