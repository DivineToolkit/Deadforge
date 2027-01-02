// Whether what plays is the game's effect, and why not.
import { useState } from "react";
import { CircleCheck, CircleHelp, Pencil, TriangleAlert, Volume2 } from "lucide-react";
import { countParts, countText, soundText, standText, type EffectInfo, type JointInfo, type Verdict } from "./info";
import { brokenText, inShort, LOOK, remarks, UNNAMED_WHY, UNUSED, type Look, type Remark } from "./remarks";
import { leftOut, rowsOf, type Node } from "./tree";
import { effectName } from "./list";
import { grouped } from "../lib/numbers";

export const VERDICT: Record<Verdict, { word: string; Icon: typeof Pencil }> = {
  exact: { word: "Exact", Icon: CircleCheck },
  seeded: { word: "Exact for this seed", Icon: CircleCheck },
  close: { word: "Close to the game", Icon: CircleCheck },
  not: { word: "Differs from the game", Icon: TriangleAlert },
  sound: { word: "Only a sound", Icon: Volume2 },
  unused: { word: "Not started by the game", Icon: CircleHelp },
  edited: { word: "Edited preview", Icon: Pencil },
};

const LEVELS = [
  ["Exact", "the same rules and random numbers as the game. Every cast in the game still rolls its own, and what carries it there can move it."],
  ["Exact for this seed", "the game would play it so with this cast. It rolls a new one each time."],
  ["Close to the game", "as it plays here, it looks like the game. Its light or fine details can differ, and an ability can move it or change its size."],
  ["Differs from the game", "something is missing here, or looks or moves otherwise in the game. The list says what, and what you can do."],
  ["Only a sound", "it draws nothing, here or in the game. The sound is not played here."],
  ["Not started by the game", "no starter was found in the game's data and code, so you will most likely never see it there unless a mod uses it. The list says how the preview plays it."],
  ["Not named", "nothing in the game's files names the effect, so it is most likely left over. It has a grade all the same, for how it would play."],
  ["Edited preview", "you turned parts off, hid them or moved control points. Your mod does not change."],
  ["Never shown here", "the light of the place where it is cast, fog, and soft edges at walls."],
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
  /** Nothing in the game's files names it. */
  unnamed: boolean;
  /** Parts are turned off. */
  cut: boolean;
  busy: boolean;
  playAnyway: () => void;
  /** Takes back everything changed by hand. */
  reset: () => void;
};

/** The verdict with its reason beside it, for the head of the page. */
export function EffectBadge({ verdict, info, open }: { verdict: Verdict; info: EffectInfo | JointInfo; open: () => void }) {
  const why = inShort(info, verdict);
  const { word, Icon } = VERDICT[verdict];
  return (
    <button className={"efx-badge " + verdict} title={why ? `${why} Click for more.` : "Click for more."} onClick={open}>
      <Icon size={13} /> {word}
    </button>
  );
}

export default function EffectReport({ verdict, info, joint, node, ended, seeded, edited, unnamed, cut, busy, playAnyway, reset }: Props) {
  const [help, setHelp] = useState(false);
  const { word, Icon } = VERDICT[verdict];
  const play = joint ?? info;
  const out = joint && node ? rowsOf(node).flatMap((r) => ((why) => (why ? [`${effectName(r.node.path) || "A child"}: ${why}.`] : []))(leftOut(node, r.place))) : [];
  const all: Remark[] = play ? remarks(play) : [];
  if (out.length) all.push({ look: "same", text: "Some of the effects it starts do not play, here or in the game.", detail: out });
  if (seeded) all.push({ look: "same", text: "You chose a fixed cast. In the game each cast rolls anew, so none looks exactly like this.", detail: [] });
  const carried = play && standText(play);
  if (carried) all.push({ look: "maybe", text: carried, detail: [] });
  if (ended) all.push({ look: "same", text: "You told it to end. When an ability does that is not known here.", detail: ["The two ways to end were read from the game's code."] });
  if (verdict === "not" && play && !all.some((r) => r.look === "differs")) all.push({ look: "differs", text: brokenText(play.points.length > 0), detail: [] });
  const detail = all.flatMap((r) => r.detail);
  return (
    <section className={"efx-verdict " + verdict}>
      <h2>
        <Icon size={18} />
        {word}
      </h2>
      {verdict === "unused" && <p>{UNUSED}</p>}
      {unnamed && verdict !== "unused" && <p>{UNNAMED_WHY}</p>}
      {verdict === "sound" && play && <p>{soundText(play)}</p>}
      {edited && (
        <p>
          You changed what plays. Your mod stays as it is.{" "}
          <button className="small-btn" onClick={reset}>
            Undo the changes
          </button>
        </p>
      )}
      {cut && <p>A part that is off also changes the random numbers of the others, as it would in the game. So not all that looks different is the work of that part.</p>}
      {verdict !== "sound" && (Object.keys(LOOK) as Look[]).map((look) => {
        const of = all.filter((r) => r.look === look);
        return (
          of.length > 0 && (
            <div key={look} className="efx-look">
              <h3>{LOOK[look]}</h3>
              <ul>
                {of.map((r) => (
                  <li key={r.text}>
                    {r.text}
                    {r.todo && <span className="efx-todo">{r.todo}</span>}
                  </li>
                ))}
              </ul>
            </div>
          )
        );
      })}
      {play?.session === null && (
        <button className="primary" disabled={busy} onClick={playAnyway}>
          Play it anyway, with other numbers
        </button>
      )}
      {play && (
        <details>
          <summary>Engine details</summary>
          <p>{countText(joint ? joint.counts : countParts(info!))}</p>
          <ul>
            {detail.map((d) => (
              <li key={d}>{d}</li>
            ))}
          </ul>
        </details>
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
        <dd>{grouped(info.max_particles)}</dd>
        {info.probe && (
          <>
            <dt>Most alive in the first seconds</dt>
            <dd>{grouped(info.probe.most_alive)}</dd>
            <dt>Ends after</dt>
            <dd>{info.probe.ends != null ? `${info.probe.ends.toFixed(2)} s` : "not in the first five seconds"}</dd>
          </>
        )}
        <dt>Random numbers</dt>
        <dd title={info.table.why ?? undefined}>{info.table.state === "verified" ? "read from your game, checked" : info.table.state === "new_build" ? "read from your game, not the version that was checked" : "not found in your game"}</dd>
      </dl>
      {info.table.why && <p className="muted small">{info.table.why}</p>}
    </section>
  );
}
