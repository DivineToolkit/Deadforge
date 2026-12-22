// What an effect is made of, and for each part whether it runs as in the game.
import { useState } from "react";
import { CircleCheck, TriangleAlert } from "lucide-react";
import { countParts, countText, differences, type EffectInfo, type Part, type PartState } from "./info";
import { effectName } from "./list";

const STATE: Record<PartState, { text: string; tag: string; hint: string }> = {
  exact: { text: "exact", tag: "ok", hint: "Runs by the game's own rules" },
  about: { text: "about right", tag: "warn", hint: "Runs, with the difference named below" },
  missing: { text: "missing", tag: "bad", hint: "The preview does not run this yet" },
  off: { text: "not run", tag: "", hint: "The game does not run it either" },
};

const LEVELS = [
  ["Exact", "the same rules and the same random numbers as the game. Every cast in the game still rolls its own."],
  ["Close up", "the game fades a sprite that fills the view. Zoom out when an effect vanishes."],
  ["About right", "the rules are the game's except for what is named."],
  ["Missing", "left out here. The game does more than you see."],
  ["Never shown here", "light of the map, fog, bloom and the final colour grading, so the game looks brighter and softer."],
];

/** Starts with a capital, unless it starts with the name of a field. */
const sentence = (s: string) => (s.startsWith("m_") ? s : s[0].toUpperCase() + s.slice(1));

function PartRow({ part }: { part: Part }) {
  const s = STATE[part.state];
  return (
    <li className={"efx-part " + part.state}>
      <span className="efx-class">{part.class}</span>
      <span className={"tag " + s.tag} title={s.hint}>
        {s.text}
      </span>
      {part.reasons.map((r) => (
        <span className="efx-reason" key={r}>
          {sentence(r)}
        </span>
      ))}
    </li>
  );
}

export default function EffectReport({ info, busy, playAnyway, open }: { info: EffectInfo; busy: boolean; playAnyway: () => void; open: (path: string) => void }) {
  const [help, setHelp] = useState(false);
  const counts = countParts(info);
  const notes = differences(info);
  const missing = info.lists.flatMap((l) => l.parts).filter((p) => p.state === "missing");
  return (
    <aside className="efx-report">
      <section className={"efx-verdict " + (info.exact ? "exact" : "not")}>
        <h2>
          {info.exact ? <CircleCheck size={18} /> : <TriangleAlert size={18} />}
          {info.exact ? "Exact" : "Not exact"}
        </h2>
        <p>{countText(counts)}</p>
        {missing.length > 0 && <p>Missing: {[...new Set(missing.map((p) => p.class))].join(", ")}.</p>}
        {notes.length > 0 && (
          <ul>
            {notes.map((n) => (
              <li key={n}>{n}</li>
            ))}
          </ul>
        )}
        {info.session == null && (
          <button className="primary" disabled={busy} onClick={playAnyway}>
            Play it anyway, not exact
          </button>
        )}
        <button className="efx-help" aria-expanded={help} onClick={() => setHelp(!help)}>
          What do these words mean?
        </button>
        {help && (
          <dl>
            {LEVELS.map(([word, what]) => (
              <div key={word}>
                <dt>{word}</dt>
                <dd>{what}</dd>
              </div>
            ))}
          </dl>
        )}
      </section>

      {info.lists
        .filter((l) => l.parts.length > 0)
        .map((l) => (
          <section key={l.name}>
            <h3>
              {l.name} <span className="muted">{l.parts.length}</span>
            </h3>
            <ul>
              {l.parts.map((p, i) => (
                <PartRow key={i} part={p} />
              ))}
            </ul>
          </section>
        ))}

      {info.children.length > 0 && (
        <section>
          <h3>
            Child effects <span className="muted">{info.children.length}</span>
          </h3>
          <p className="muted small">The game starts these with this effect. They are not played here: open one to see it alone.</p>
          <ul>
            {info.children.map((c, i) => (
              <li className="efx-part" key={i}>
                {c.found ? (
                  <button className="efx-link" title={c.path} disabled={busy} onClick={() => open(c.path)}>
                    {effectName(c.path)}
                  </button>
                ) : (
                  <span className="efx-class">{c.path || "No file named"}</span>
                )}
                {!c.found && <span className="tag bad">not in the game</span>}
                {c.disabled && <span className="tag">off in the file</span>}
                {c.end_cap && <span className="tag">at the end</span>}
                {c.delay > 0 && <span className="tag">after {Number(c.delay.toFixed(2))} s</span>}
              </li>
            ))}
          </ul>
        </section>
      )}

      {info.textures.length > 0 && (
        <section>
          <h3>
            Textures <span className="muted">{info.textures.length}</span>
          </h3>
          <ul>
            {info.textures.map((t) => (
              <li className="efx-part" key={t.name}>
                <span className="efx-class">{t.name}</span>
                {t.error && <span className="efx-reason">{sentence(t.error)}</span>}
              </li>
            ))}
          </ul>
        </section>
      )}

      <section>
        <h3>Numbers</h3>
        <dl className="efx-facts">
          <dt>Most particles the file allows</dt>
          <dd>{info.max_particles.toLocaleString()}</dd>
          {info.probe && (
            <>
              <dt>Most alive in the first seconds</dt>
              <dd>{info.probe.most_alive.toLocaleString()}</dd>
              <dt>Ends after</dt>
              <dd>{info.probe.ends != null ? `${info.probe.ends.toFixed(2)} s` : "not in the first five seconds"}</dd>
            </>
          )}
          <dt>Random numbers</dt>
          <dd title={info.table.why ?? undefined}>{info.table.state === "verified" ? "read from your game, checked" : info.table.state === "new_build" ? "read from your game, new version" : "not found in your game"}</dd>
        </dl>
        {info.table.why && <p className="muted small">{info.table.why}</p>}
      </section>
    </aside>
  );
}
