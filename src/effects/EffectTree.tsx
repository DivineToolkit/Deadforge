// The systems an effect starts, down to the last: open one alone, or choose which are seen while all play.
import { Copy, Eye, EyeOff, Headphones } from "lucide-react";
import { useLive, type Live } from "./live";
import { effectName } from "./list";
import { lookText, usesText } from "./look";
import { isShown, placeKey, toggled, type Shown } from "./shown";
import Still from "./Still";
import { leftOut, rowsOf, takenAt, type Node } from "./tree";
import type { Taken } from "../effect-edit/taken";
import { grouped } from "../lib/numbers";

const PLAYS = {
  alike: { text: "plays as in the game", tag: "ok", hint: "Every part of it and of what it starts runs here by the game's rules" },
  fully: { text: "about right", tag: "warn", hint: "Every part of it and of what it starts runs here, but some only about right" },
  partly: { text: "plays partly", tag: "warn", hint: "Some parts of it, or of what it starts, are missing here" },
  nothing: { text: "nothing to see yet", tag: "bad", hint: "The preview cannot draw what this draws, or makes no particles of it" },
};

/** "5 exact, 1 missing" */
function parts({ counts: n }: Node): string {
  const all = [n.exact && `${n.exact} exact`, n.about && `${n.about} about right`, n.unsure && `${n.unsure} not compared`, n.missing && `${n.missing} missing`].filter(Boolean);
  return all.join(", ") || "no parts that run";
}

function Alive({ live, system }: { live: Live<number[]>; system: number }) {
  const n = useLive(live, (all) => all[system] ?? 0);
  return (
    <span className={"efx-alive" + (n ? "" : " none")} title="Particles alive now">
      {grouped(n)}
    </span>
  );
}

type Props = {
  root: Node;
  /** How the tags go with the verdict. */
  note: string | null;
  /** Who the effect belongs to. */
  hero?: string;
  /** The system that is open on its own. */
  place: number[];
  busy: boolean;
  open: (place: number[]) => void;
  /** While the systems play together: the key of each that plays, and which are seen. */
  together: { from: number[]; /** Only what is below it is seen, while all play. */ only: number[]; systems: Map<string, number>; shown: Shown; setShown: (s: Shown) => void; live: Live<number[]> } | null;
  parents: string[] | null;
  openPath: (path: string) => void;
  /** Keeps an emitter, to put it into another effect. */
  take: (t: Taken) => void;
};

export default function EffectTree({ root, note, hero, place, busy, open, together, parents, openPath, take }: Props) {
  const rows = rowsOf(root);
  const here = placeKey(place);
  return (
    <section>
      <h3>
        Systems <span className="muted">{rows.length}</span>
        {hero && <span className="efx-hero">{hero}</span>}
      </h3>
      {rows.length > 1 && <p className="muted small">{together?.only.length ? "All play, and only this part is seen. Click another to see that alone." : together ? "All play together. The eye hides a system, the headphones leave only it." : "The game starts these with the effect. Click one to see it alone."}</p>}
      {note && <p className="muted small">{note}</p>}
      <ul className="efx-tree" aria-label="Systems of this effect">
        {rows.map(({ node, place: at }) => {
          const key = placeKey(at);
          // Below the system that plays, a key counts from it.
          const own = together && at.length >= together.from.length && together.from.every((n, i) => at[i] === n) ? placeKey(at.slice(together.from.length)) : null;
          const system = own == null ? undefined : together!.systems.get(own);
          const why = leftOut(root, at);
          const part = !!together && together.only.every((n, i) => at[i] === n);
          const seen = !together || own == null || (part && isShown(together.shown, own));
          const plays = PLAYS[node.plays];
          return (
            <li key={key} className={"efx-node" + (key === here && (!together || together.only.length) ? " on" : "") + (seen ? "" : " unseen")} style={{ paddingLeft: Math.min(at.length, 5) * 14 }}>
              <Still path={node.found ? node.path : null} moving="always" className="of-row" />
              <div className="efx-node-text">
                {node.found ? (
                  <button className="efx-link" title={node.path} disabled={busy} aria-current={key === here && (!together || together.only.length) ? "true" : undefined} onClick={() => open(at)}>
                    {effectName(node.path)}
                  </button>
                ) : (
                  <span>{node.path ? effectName(node.path) : "No file named"}</span>
                )}
                {node.found && (
                  <span className="efx-node-look" title={node.look.uses.join("\n") || undefined}>
                    {lookText(node.look)}
                    {node.look.uses.length > 0 && <span className="muted"> · {usesText(node.look.uses)}</span>}
                  </span>
                )}
                <span className="efx-node-more">
                  {node.found && node.plays !== "alike" && (
                    <span className={"tag " + plays.tag} title={plays.hint}>
                      {plays.text}
                    </span>
                  )}
                  {!node.found && <span className="tag bad">not in the game</span>}
                  {node.disabled && <span className="tag">off in the file</span>}
                  {node.end_cap && (
                    <span className="tag" title="The game starts it when the effect is told to end: press End it now while all play together">
                      at the end
                    </span>
                  )}
                  {node.counts.before_end > 0 && (
                    <span className="tag" title="These stop when the effect is told to end">
                      {node.counts.before_end} until the end
                    </span>
                  )}
                  {node.counts.after_end > 0 && (
                    <span className="tag" title="These run only after the effect is told to end: press End it now to see them">
                      {node.counts.after_end} for the ending
                    </span>
                  )}
                  {node.delay > 0 && <span className="tag">after {Number(node.delay.toFixed(2))} s</span>}
                  {together && own != null && system == null && (
                    <span className="tag" title={why ?? undefined}>
                      not played
                    </span>
                  )}
                  {node.found && <span>{parts(node)}</span>}
                </span>
              </div>
              <span className="efx-node-side">
                {together && part && system != null && (
                  <span className="efx-node-acts">
                    <Alive live={together.live} system={system} />
                    <SeenButtons shown={together.shown} set={together.setShown} at={own!} name={effectName(node.path)} />
                  </span>
                )}
                {node.found && at.length > 0 && (
                  <button className="efx-mini" aria-label={`Take ${effectName(node.path)} for another effect`} title="Take it for another effect" onClick={() => take(takenAt(root, at))}>
                    <Copy size={13} />
                  </button>
                )}
              </span>
            </li>
          );
        })}
      </ul>
      {parents && parents.length > 0 && <UsedBy parents={parents} open={openPath} />}
    </section>
  );
}

/** Show or hide, and solo, for a system or a renderer. */
export function SeenButtons({ shown, set, at, name }: { shown: Shown; set: (s: Shown) => void; at: string; name: string }) {
  const [hidden, solo] = [shown.hidden.includes(at), shown.solo.includes(at)];
  return (
    <>
      <button className={"efx-mini" + (hidden ? " on" : "")} aria-pressed={hidden} aria-label={`Hide ${name}`} title={hidden ? "Show it again" : "Hide it"} onClick={() => set(toggled(shown, "hidden", at))}>
        {hidden ? <EyeOff size={13} /> : <Eye size={13} />}
      </button>
      <button className={"efx-mini" + (solo ? " on" : "")} aria-pressed={solo} aria-label={`Show only ${name}`} title={solo ? "Show the others again" : "Show only this"} onClick={() => set(toggled(shown, "solo", at))}>
        <Headphones size={13} />
      </button>
    </>
  );
}

const FEW = 4;
function UsedBy({ parents, open }: { parents: string[]; open: (path: string) => void }) {
  const row = (p: string) => (
    <li key={p}>
      <button className="efx-link" title={p} onClick={() => open(p)}>
        {effectName(p)}
      </button>
    </li>
  );
  return (
    <div className="efx-used">
      <span className="muted small">Started by {parents.length === 1 ? "one effect" : `${parents.length} effects`}:</span>
      <ul>{parents.slice(0, FEW).map(row)}</ul>
      {parents.length > FEW && (
        <details>
          <summary className="small">{parents.length - FEW} more</summary>
          <ul>{parents.slice(FEW, 200).map(row)}</ul>
        </details>
      )}
    </div>
  );
}
