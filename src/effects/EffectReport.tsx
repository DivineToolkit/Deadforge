// Whether what plays is the game's effect, and why not.
import { useState } from "react";
import { CircleCheck, CircleHelp, Pencil, TriangleAlert } from "lucide-react";
import { countParts, countText, differences, jointNotes, standText, type EffectInfo, type JointInfo, type Verdict } from "./info";
import { plainName } from "./classes";
import { STATE } from "./EffectParts";
import { leftOut, rowsOf, type Node } from "./tree";
import { effectName } from "./list";

export const VERDICT: Record<Verdict, { word: string; Icon: typeof Pencil }> = {
  exact: { word: "Exact", Icon: CircleCheck },
  seeded: { word: "Exact for this seed", Icon: CircleCheck },
  unsure: { word: "Cannot say", Icon: CircleHelp },
  not: { word: "Not exact", Icon: TriangleAlert },
  edited: { word: "Edited preview", Icon: Pencil },
};

const LEVELS = [
  ["Exact", "the same rules and the same random numbers as the game. Every cast in the game still rolls its own."],
  ["Exact for this seed", "the engine plays it so when it is given this seed. The game gives its effects none, so no cast looks like this one."],
  ["About right", "the rules are the game's except for what is named."],
  ["Cannot say", "it runs, but by a rule that is not proven from the game yet."],
  ["Missing", "left out here. The game does more than you see."],
  ["Edited preview", "you turned parts off, hid them or moved control points. Your mod does not change."],
  ["Never shown here", "the light of the place where it is cast, fog, and soft edges at walls."],
  ["The picture itself", "the game's glow and tone curve, as read from its files and shaders. How bright the frame goes into them is worked out, not proven."],
  ["Textures by chance", "where a file turns or moves a texture by chance for each particle, it is by other random numbers than the game's on the textures above the first, and may be on the first."],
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
  /** It plays with a seed. */
  seeded: boolean;
  /** Something is changed by hand. */
  edited: boolean;
  /** Parts are turned off. */
  cut: boolean;
  busy: boolean;
  playAnyway: () => void;
  /** Takes back everything changed by hand. */
  reset: () => void;
};

export default function EffectReport({ verdict, info, joint, node, ended, seeded, edited, cut, busy, playAnyway, reset }: Props) {
  const [help, setHelp] = useState(false);
  const { word, Icon } = VERDICT[verdict];
  const out = joint && node ? rowsOf(node).flatMap((r) => ((why) => (why ? [`${effectName(r.node.path) || "A child"}: ${why}.`] : []))(leftOut(node, r.place))) : [];
  const notes = joint ? [...jointNotes(joint), ...(out.length ? [`Not played: ${out.join(" ")}`] : [])] : info ? differences(info) : [];
  if (seeded) notes.push("You chose a fixed seed. The game deals its random values without one, so no cast in the game looks exactly like this.");
  const carried = (joint ?? info) && standText((joint ?? info)!);
  if (carried) notes.push(carried);
  if (ended) notes.push("You told it to end. The two ways to end were read from the game's code; at which moment an ability does it is not known here.");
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
      {cut && <p>A part that is off also changes the random numbers of the others, as it would in the game. So not all that looks different is the work of that part.</p>}
      {(joint || info) && <p>{countText(joint ? joint.counts : countParts(info!))}</p>}
      {joint && joint.lowered.length > 0 && (
        <details>
          <summary>What is not as in the game</summary>
          <ul>
            {joint.lowered.map((l, i) => (
              <li key={i}>
                {plainName(l.class)}
                {l.parts > 1 && ` (${l.parts} parts)`}, {STATE[l.state].text}: {l.reason}
              </li>
            ))}
          </ul>
        </details>
      )}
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
