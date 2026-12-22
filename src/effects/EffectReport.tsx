// Whether what plays is the game's effect, and why not.
import { useState } from "react";
import { CircleCheck, CircleHelp, Layers, Pencil, TriangleAlert } from "lucide-react";
import { countParts, countText, differences, jointNotes, type EffectInfo, type JointInfo, type Verdict } from "./info";
import { plainName } from "./classes";
import { leftOut, rowsOf, type Node } from "./tree";
import { effectName } from "./list";

export const VERDICT: Record<Verdict, { word: string; Icon: typeof Layers }> = {
  exact: { word: "Exact", Icon: CircleCheck },
  unsure: { word: "Cannot say", Icon: CircleHelp },
  not: { word: "Not exact", Icon: TriangleAlert },
  edited: { word: "Edited preview", Icon: Pencil },
  together: { word: "Together, approximate", Icon: Layers },
};

const LEVELS = [
  ["Exact", "the same rules and the same random numbers as the game. Every cast in the game still rolls its own."],
  ["About right", "the rules are the game's except for what is named."],
  ["Cannot say", "it runs, but nobody checked yet what it needs from the game."],
  ["Missing", "left out here. The game does more than you see."],
  ["Edited preview", "you turned parts off, hid them or moved control points. Your mod does not change."],
  ["Together, approximate", "the effect with what it starts, each system simulated on its own."],
  ["Never shown here", "light of the map, fog, bloom and the final colour grading, so the game looks brighter and softer."],
  ["Close up", "the game fades a sprite that fills the view. Zoom out when an effect vanishes."],
];

type Props = {
  verdict: Verdict;
  info: EffectInfo | null;
  joint: JointInfo | null;
  /** The system that plays with what it starts. */
  node: Node | null;
  /** It is told to end. */
  ended: boolean;
  /** Something is changed by hand. */
  edited: boolean;
  busy: boolean;
  playAnyway: () => void;
  /** Takes back everything changed by hand. */
  reset: () => void;
};

export default function EffectReport({ verdict, info, joint, node, ended, edited, busy, playAnyway, reset }: Props) {
  const [help, setHelp] = useState(false);
  const { word, Icon } = VERDICT[verdict];
  const out = joint && node ? rowsOf(node).flatMap((r) => ((why) => (why ? [`${effectName(r.node.path) || "A child"}: ${why}.`] : []))(leftOut(node, r.place))) : [];
  const notes = joint ? [...jointNotes(joint), ...(out.length ? [`Not played: ${out.join(" ")}`] : [])] : info ? differences(info) : [];
  if (ended) notes.push("You told it to end. How abilities do that was read from the game's code only in part, so the ending may differ.");
  const missing = info?.lists.flatMap((l) => l.parts).filter((p) => p.state === "missing") ?? [];
  const session = (joint ?? info)?.session;
  return (
    <section className={"efx-verdict " + verdict}>
      <h2>
        <Icon size={18} />
        {word}
      </h2>
      {edited && (
        <p>
          You changed what plays. Your mod stays as it is.{" "}
          <button className="small-btn" onClick={reset}>
            Undo the changes
          </button>
        </p>
      )}
      {info && !joint && <p>{countText(countParts(info))}</p>}
      {missing.length > 0 && !joint && <p>Missing: {[...new Set(missing.map((p) => plainName(p.class)))].join(", ")}.</p>}
      {notes.length > 0 && (
        <ul>
          {notes.map((n) => (
            <li key={n}>{n}</li>
          ))}
        </ul>
      )}
      {session === null && (
        <button className="primary" disabled={busy} onClick={playAnyway}>
          Play it anyway, not exact
        </button>
      )}
      <button className="efx-help" aria-expanded={help} onClick={() => setHelp(!help)}>
        What do these words mean?
      </button>
      {help && (
        <dl>
          {LEVELS.map(([w, what]) => (
            <div key={w}>
              <dt>{w}</dt>
              <dd>{what}</dd>
            </div>
          ))}
        </dl>
      )}
    </section>
  );
}

export function Facts({ info }: { info: EffectInfo }) {
  return (
    <section>
      <h3>Numbers</h3>
      <dl className="efx-facts">
        <dt>Most particles the file allows</dt>
        <dd>{info.max_particles.toLocaleString("en")}</dd>
        {info.probe && (
          <>
            <dt>Most alive in the first seconds</dt>
            <dd>{info.probe.most_alive.toLocaleString("en")}</dd>
            <dt>Ends after</dt>
            <dd>{info.probe.ends != null ? `${info.probe.ends.toFixed(2)} s` : "not in the first five seconds"}</dd>
          </>
        )}
        <dt>Random numbers</dt>
        <dd title={info.table.why ?? undefined}>{info.table.state === "verified" ? "read from your game, checked" : info.table.state === "new_build" ? "read from your game, new version" : "not found in your game"}</dd>
      </dl>
      {info.table.why && <p className="muted small">{info.table.why}</p>}
    </section>
  );
}
