// "Use for an ability": which effect of which ability the open one takes the place of.
import { Fragment, useEffect, useMemo, useState } from "react";
import { abilityLabels, codeWords, effectName, type EffectFile } from "../effects/list";
import Still from "../effects/Still";
import type { Ability, Known } from "../effects/tree";
import { useFocusBack } from "../lib/dialog";
import { toast } from "../lib/toast";
import { checkPut, giveBack, putAlone, putEffect, readSlots, revertEdit } from "./api";
import { Num } from "./Controls";
import type { End } from "./copying";
import { refusalOf } from "./model";
import { isEnded, isShared, othersText, slotNames, standInText, startAt, startersOf, unnamedOf, type Slot, type StandIn } from "./slots";

type Props = {
  /** The effect that is put somewhere. */
  from: string;
  files: EffectFile[];
  known: Map<string, Known> | null;
  abilities: Ability[];
  /** Heroes' code names to the names players know. */
  heroes: Record<string, string>;
  close: () => void;
  /** It is put: opens the file at this path; `notes`: what to know about it. */
  done: (path: string, notes: string[]) => void;
};
type Chosen = { path: string; slot: Slot | null };

let last = { from: "", hero: "", ability: "" };

const intoView = (e: HTMLElement | null) => e?.scrollIntoView({ block: "nearest" });

export default function SlotSheet({ from, files, known, abilities, heroes, close, done }: Props) {
  useFocusBack();
  const names = useMemo(() => [...new Set(abilities.flatMap((a) => a.heroes.map((h) => heroes[h])).filter(Boolean))].sort((a, b) => a.localeCompare(b)), [abilities, heroes]);
  const [start] = useState(() => startAt(from, files.find((f) => f.path === from)?.hero, names, last));
  const [hero, setHero] = useState(start.hero);
  const [ability, setAbility] = useState(start.ability);
  const [slots, setSlots] = useState<Slot[] | null>(null);
  const [chosen, setChosen] = useState<Chosen | null>(null);
  const [check, setCheck] = useState<StandIn | null>(null);
  const [end, setEnd] = useState<End | null>(null);
  const [why, setWhy] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [round, setRound] = useState(0);
  last = { from, hero, ability };
  const offered = useMemo(() => abilities.filter((a) => (hero ? a.heroes.some((h) => heroes[h] === hero) : !a.heroes.length)), [abilities, heroes, hero]);
  const { named, unnamed } = useMemo(() => abilityLabels(offered), [offered]);
  const nameOf = useMemo(() => new Map(abilities.map((a) => [a.code, a.name || codeWords(a.code)])), [abilities]);
  const others = useMemo(() => (hero && known ? unnamedOf(files, hero, new Set(abilities.flatMap((a) => a.effects)), known) : []), [files, hero, known, abilities]);

  useEffect(() => {
    let live = true;
    setSlots(null);
    setChosen(null);
    setWhy(null);
    if (ability)
      readSlots(ability).then(
        (s) => live && setSlots(s),
        (e) => live && setWhy(refusalOf(e).said),
      );
    return () => void (live = false);
  }, [ability, round]);
  useEffect(() => {
    let live = true;
    setCheck(null);
    if (!chosen) return;
    setWhy(null);
    checkPut(from, chosen.path, chosen.slot?.use.sets.map((s) => s.point) ?? []).then(
      (c) => {
        if (!live) return;
        setCheck(c);
        setEnd(isEnded(chosen.slot?.use ?? null) ? null : c.end);
      },
      (e) => live && setWhy(refusalOf(e).said),
    );
    return () => void (live = false);
  }, [from, chosen]);
  useEffect(() => {
    const key = (e: KeyboardEvent) => e.key === "Escape" && (e.stopPropagation(), close());
    window.addEventListener("keydown", key, true);
    return () => window.removeEventListener("keydown", key, true);
  }, [close]);

  const act = async (run: () => Promise<void>) => {
    setBusy(true);
    setWhy(null);
    try {
      await run();
    } catch (e) {
      setWhy(refusalOf(e).said);
    }
    setBusy(false);
  };
  const name = effectName(from);
  const put = (alone: boolean) =>
    act(async () => {
      const { path, slot } = chosen!;
      const made = alone ? await putAlone(from, ability, slot!.alone.map((a) => a.field), end) : await putEffect(from, path, end);
      toast(`“${name}” is in the place of “${effectName(path)}” now${slot ? `, for ${nameOf.get(ability)}` : ""}.`);
      done(made.path, ["From here on change it in this place. Both start the same emitters, so what you change in one of those shows in the one you made too.", ...made.notes]);
    });
  const back = (s: Slot) =>
    act(async () => {
      if (isOwnFile(s)) for (const a of s.alone) await giveBack(ability, a.field);
      else await revertEdit(s.path);
      setRound((n) => n + 1);
    });
  const labels = slots ? slotNames(slots) : [];
  const slot = chosen?.slot;
  const own = !!slot && isOwnFile(slot);
  const starters = slot ? startersOf(slot.path, known) : null;
  const shared = slot && !own ? othersText(slot, starters, (c) => nameOf.get(c) ?? codeWords(c)) : [];
  const gets = chosen && (check || !why) && (
    <div className="fxe-gets" key={check ? "told" : "read"} ref={intoView}>
      <h4>What it gets there</h4>
      {!check && <p className="muted small">Reading both effects…</p>}
      {check && (
        <>
          {check.end && (
            <div className="fxe-line small">
              <label>
                <input type="checkbox" checked={!!end} disabled={busy} onChange={(e) => setEnd(e.target.checked ? check.end : null)} /> End it when the old one would be over
              </label>
              {end && <Num label="Seconds until it ends" tag="after" unit="s" most={600} value={end.seconds} set={(seconds) => setEnd({ ...end, seconds: Math.max(0.05, seconds) })} />}
            </div>
          )}
          {standInText(check, slot?.use ?? null, end).map(({ text, ok }) => (
            <p key={text} className={"small " + (ok ? "muted" : "fxe-warn")}>
              {text}
            </p>
          ))}
          {shared.map((t) => (
            <p className="small" key={t}>
              {t}
            </p>
          ))}
          {slot && !own && isShared(slot, starters) && <p className="small">It changes there as well{slot.alone.length > 0 ? ", unless you put it here only" : ""}.</p>}
          {slot && slot.alone.length > 1 && <p className="small">The ability names this file in {slot.alone.length} places. “Put it here only” changes all of them.</p>}
          {slot?.now && <p className="small">What is there in your mod now is replaced.</p>}
        </>
      )}
    </div>
  );
  return (
    <div className="ask-dim" onPointerDown={(e) => e.target === e.currentTarget && close()}>
      <div className="ask-card fxe-sheet" role="dialog" aria-label={`Use ${name} for an ability`}>
        <h3>Use “{name}” for an ability</h3>
        <div className="fxe-line">
          <select
            aria-label="Hero"
            value={hero}
            disabled={busy}
            onChange={(e) => {
              setHero(e.target.value);
              setAbility("");
              setChosen(null);
            }}
          >
            <option value="">Items and others</option>
            {names.map((h) => (
              <option key={h}>{h}</option>
            ))}
          </select>
          <select aria-label="Ability" value={ability} disabled={busy} onChange={(e) => setAbility(e.target.value)}>
            <option value="">{hero ? "Pick an ability…" : "Pick an item…"}</option>
            {[...named, ...unnamed].map(([code, label]) => (
              <option key={code} value={code} title={code}>
                {label}
              </option>
            ))}
          </select>
        </div>
        <div className="fxe fxe-sheet-body">
          {!ability && <p className="muted small">Pick whose effect it replaces. You then see every effect that the ability plays.</p>}
          {ability && !slots && !why && <p className="muted small">Reading what it plays…</p>}
          {slots && (
            <ul role="radiogroup" aria-label="Effects of the ability">
              {slots.map((s, i) => (
                <Fragment key={`${s.path} ${s.use.field} ${i}`}>
                  <li className="fxe-slot">
                    <label>
                      <input type="radio" name="slot" disabled={busy || s.missing || s.path === from} checked={chosen?.slot === s} onChange={() => setChosen({ path: s.path, slot: s })} />
                      <Still path={known?.get(s.path)?.shows ?? s.path} className="of-row" />
                      <span className="fxe-grow">
                        <b>{labels[i]}</b>
                        <span className="muted small" title={s.path}>
                          {effectName(s.path)}
                        </span>
                        {s.missing && <span className="small fxe-warn">The game does not have this file.</span>}
                        {s.now && <span className="small">“{effectName(s.now)}” is here in your mod.</span>}
                      </span>
                    </label>
                    {(s.now || (isOwnFile(s) && s.alone.length > 0)) && (
                      <button className="small-btn ghost" disabled={busy} onClick={() => void back(s)}>
                        Give the game's back
                      </button>
                    )}
                  </li>
                  {gets && chosen?.slot === s && <li>{gets}</li>}
                </Fragment>
              ))}
            </ul>
          )}
          {others.length > 0 && (
            <label className="fxe-stack">
              <span className="muted small">Or one of {hero}'s effects that no ability names. We do not know when the game plays these, and many are likely unused.</span>
              <select value={chosen && !chosen.slot ? chosen.path : ""} disabled={busy} onChange={(e) => setChosen(e.target.value ? { path: e.target.value, slot: null } : null)}>
                <option value="">Pick one of {others.length}…</option>
                {others.map((f) => (
                  <option key={f.path} value={f.path} title={f.path}>
                    {effectName(f.path)}
                  </option>
                ))}
              </select>
            </label>
          )}
          {chosen && !chosen.slot && gets}
          {why && (
            <p className="fxe-bad" role="alert">
              {why}
            </p>
          )}
        </div>
        <div className="ask-row">
          <button className="ghost" disabled={busy} onClick={close}>
            Cancel
          </button>
          {slot && slot.alone.length > 0 && (own || isShared(slot, starters)) && (
            <button className={own ? "primary" : ""} disabled={!check || busy} title="The ability data in your mod then names a file of its own. Pack again after each game update" onClick={() => void put(true)}>
              Put it here only
            </button>
          )}
          {!own && (
            <button className="primary" disabled={!check || busy} onClick={() => void put(false)}>
              Put it here
            </button>
          )}
        </div>
      </div>
    </div>
  );
}

/** The ability data of the mod names a file of the mod's own there. */
const isOwnFile = (s: Slot) => s.path.startsWith("particles/deadforge/");
