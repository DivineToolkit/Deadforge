import { useMemo, useState } from "react";
import { Check, Users } from "lucide-react";
import { heroLabel, useHeroNames } from "../lib/heroes";
import FindBox from "./FindBox";
import HeroFace, { type FaceFrom } from "./HeroFace";
import Popover from "./Popover";
import "./hero-pick.css";

export type HeroChoice = { id: string; /** A small line under the name. */ note?: string };

/** Choosing a hero, the same on every page: a button with the face, and a grid of all of them under it. */
export default function HeroPick({ heroes, others = [], value, all, none = "Pick a hero", onPick, disabled, from }: { heroes: HeroChoice[]; /** Voices that are no playable hero. */ others?: HeroChoice[]; value: string | null; /** What "no hero" is called, when that can be chosen. */ all?: string; none?: string; onPick: (id: string | null) => void; disabled?: boolean; from?: FaceFrom }) {
  const names = useHeroNames();
  const [find, setFind] = useState("");
  const label = (id: string) => heroLabel(id, names);
  const sorted = useMemo(() => [heroes, others].map((l) => l.map((h) => ({ ...h, name: heroLabel(h.id, names) })).sort((a, b) => a.name.localeCompare(b.name))), [heroes, others, names]);
  // "Seven (gigawatt)" is just Seven here: the code is in the tooltip and can be searched for. A form such as "haze_wip" keeps it.
  const short = (name: string) => name.replace(/ \([^_]+\)$/, "");
  const has = (h: { name: string; id: string }) => (h.name + " " + h.id).toLowerCase().includes(find.trim().toLowerCase());
  const [main, rest] = sorted.map((l) => l.filter(has));
  return (
    <Popover
      className="hp-btn"
      panel="hp-panel"
      disabled={disabled}
      title="Choose a hero"
      label={
        <>
          {value ? <HeroFace hero={value} size={22} from={from} /> : <Users size={16} />}
          <b>{value ? short(label(value)) : (all ?? none)}</b>
        </>
      }
    >
      {(close) => {
        const go = (id: string | null) => (onPick(id), setFind(""), close());
        return (
          <>
            {heroes.length + others.length > 12 && <FindBox value={find} onChange={setFind} label="Find a hero" placeholder="Find a hero" />}
            {all && !find && (
              <button className={"hp-all" + (value ? "" : " on")} onClick={() => go(null)}>
                <Users size={16} /> {all} {!value && <Check size={14} />}
              </button>
            )}
            <div className="hp-grid">
              {main.map((h) => (
                <button key={h.id} className={"hp-hero" + (h.id === value ? " on" : "")} title={h.note ? `${h.name}: ${h.note}` : h.name} onClick={() => go(h.id)}>
                  <HeroFace hero={h.id} size={48} from={from} />
                  <span>{short(h.name)}</span>
                </button>
              ))}
            </div>
            {rest.length > 0 && (
              <>
                <h4 className="pop-h">Other voices</h4>
                <div className="hp-rest">
                  {rest.map((h) => (
                    <button key={h.id} className={"hp-other" + (h.id === value ? " on" : "")} onClick={() => go(h.id)}>
                      <span>{h.name}</span> {h.note && <span className="muted">{h.note}</span>}
                    </button>
                  ))}
                </div>
              </>
            )}
            {!main.length && !rest.length && <p className="muted small">No hero is called that.</p>}
          </>
        );
      }}
    </Popover>
  );
}
