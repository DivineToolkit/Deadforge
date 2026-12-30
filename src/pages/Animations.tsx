import { Fragment, useEffect, useMemo, useRef, useState } from "react";
import { notifyEdits, useExternalEdits } from "../lib/edits";
import { editCall } from "../lib/editCall";
import type { AnimClip as Clip, AnimGraphRow as GraphRow, AnimGraphView as GraphView, AnimHero, GraphSlot as Slot } from "../lib/commands.gen";
import { heroLabel, heroNames as readHeroNames, rememberedHero, rememberHero, useHeroNames } from "../lib/heroes";
import { clipFolder, clipName, graphGroups, homeFolder, screenOf, words, softenLabel, SOFTEN_HELP } from "../lib/animNames";
import { Eye, Repeat, RotateCcw, Shuffle, Undo2 } from "lucide-react";
import GameTest from "../components/GameTest";
import { blame, wasCancelled } from "../lib/jobs";
import { useSaidHere } from "../lib/saidHere";
import { latest } from "../lib/latest";


/** Head turns past this twist a bare neck visibly (most gameplay clips stay under 25°). */
const BIG_TURN = 45;

/** Said instead of an error. */
const READ_CANCELLED = "Reading the animations was cancelled.";

export default function Animations({ active = true, epoch }: { active?: boolean; epoch: number }) {
  const [heroes, setHeroes] = useState<AnimHero[] | null>(null);
  const [hero, setHero] = useState<string>("");
  const [graphs, setGraphs] = useState<GraphRow[] | null>(null);
  const [graph, setGraph] = useState<string>("");
  const [view, setView] = useState<GraphView | null>(null);
  const [clips, setClips] = useState<Clip[]>([]);
  const [noClips, setNoClips] = useState(false);
  const [pickFor, setPickFor] = useState<Slot | null>(null);
  const [query, setQuery] = useState("");
  const [err, setErr] = useState("");
  const [edits, setEdits] = useState(0);
  const [bump, setBump] = useState(0);
  // Physics changes a camera repair took along, shown until the creator has read them.
  const [lost, setLost] = useState<string[]>([]);
  const [softening, setSoftening] = useState<string | null>(null);

  const h = heroes?.find((x) => x.variation === hero) ?? null;

  // Build the hero's model in the background, so Preview opens the viewer at once.
  useEffect(() => {
    if (h?.model) editCall("model_prepare", { path: h.model }).catch(() => {});
  }, [h?.model]);

  // Reading the heroes also puts moved menu cameras back, so it is done again after every undo.
  const asked = useRef(latest()).current;
  const said = useSaidHere(active);
  const mod = useRef(epoch);
  mod.current = epoch;
  const loadHeroes = async () => {
    const newest = asked();
    said.forget("animations");
    // A read that was overtaken has nothing to say, not even that it failed.
    const hs = await editCall("anim_heroes").catch((e) => {
      if (!newest()) {
        // Its row stays, with why.
        if (!wasCancelled(e)) blame("animations", e);
        return null;
      }
      // The strip says it while the page is not there to.
      said.ended("animations", e);
      throw e;
    });
    if (!hs) return;
    // A repair is a change of the mod: the bar shows it as not saved.
    if (hs.some((x) => x.cameras?.changed.length || x.physics_dropped?.length)) notifyEdits();
    // A drop is told only once, so keep it even from a reply that came too late.
    const gone = mod.current === epoch ? hs.flatMap((x) => x.physics_dropped ?? []) : [];
    if (gone.length) setLost((cur) => [...new Set([...cur, ...gone])]);
    const names = await readHeroNames();
    if (!newest()) return;
    setHeroes(hs);
    const own = hs.filter((x) => x.in_mod).map((x) => x.variation);
    const first = rememberedHero(hs.map((x) => x.variation), own, names) ?? hs[0]?.variation ?? "";
    setHero((cur) => (hs.some((x) => x.variation === cur) ? cur : first));
  };
  const fail = (e: unknown) => setErr(wasCancelled(e) ? READ_CANCELLED : String(e));
  const readAll = () => {
    setErr("");
    loadHeroes().then(refreshEdits).catch(fail);
  };
  useEffect(() => {
    // Another mod: what is listed belongs to the last one.
    setHeroes(null);
    setGraphs(null);
    setGraph("");
    setView(null);
    setLost([]);
    readAll();
  }, [epoch]);

  const heroNames = useHeroNames();
  const loadGraphs = () =>
    hero
      ? editCall("anim_graphs", { variation: hero }).then((gs) => {
          setGraphs(gs);
          setGraph((cur) => (gs.some((g) => g.path === cur) ? cur : (gs.find((g) => g.name === "hero_ui") ?? gs[0])?.path ?? ""));
        })
      : Promise.resolve();

  useEffect(() => {
    setPickFor(null);
    if (!h) return;
    loadGraphs().catch((e) => setErr(String(e)));
  }, [hero, heroes]);

  // A hero's helper (a bird, a turret) moves with its own skeleton, and only its own clips play on it.
  const skeleton = view?.info.skeleton ?? "";
  // Heroes may share a graph and a skeleton: show this one.
  const viewed = (skeleton && h?.skeleton === skeleton && h.model) || (view?.model ?? null);
  const listed = useRef("");
  useEffect(() => {
    if (listed.current !== skeleton) (setClips([]), setNoClips(false));
    listed.current = skeleton;
    if (!skeleton) return;
    let live = true;
    editCall("anim_clips", { skeleton, model: viewed })
      .then((c) => live && (setClips(c), setNoClips(!c.length)))
      .catch((e) => live && setErr(String(e)));
    return () => {
      live = false;
    };
  }, [skeleton, viewed, heroes]);

  const loadView = () => (graph ? editCall("anim_graph", { path: graph }).then(setView) : Promise.resolve(setView(null)));
  useEffect(() => {
    setPickFor(null);
    loadView().catch((e) => setErr(String(e)));
  }, [graph, heroes]);

  const refreshEdits = () =>
    editCall("game_addons")
      .then((i) => {
        setEdits(i.anim_edits + i.clip_edits + i.camera_edits);
        setBump((n) => n + 1);
      })
      .catch(() => {});
  /** After an undo or a revert everything on the page may be another. */
  const reload = async () => {
    await loadHeroes();
    await Promise.all([loadView(), refreshEdits()]);
  };
  const stale = useRef(false);
  useExternalEdits(() => {
    setErr("");
    said.forget("animations");
    if (active) void reload().catch(fail);
    else stale.current = true;
  });
  useEffect(() => {
    if (!active || !stale.current) return;
    stale.current = false;
    void reload().catch(fail);
  }, [active]);

  const clipAt = (path: string) => clips.find((c) => c.clip.toLowerCase() === path.toLowerCase());
  const NO_VIEW = "The 3D viewer can't play this one: this hero's model does not have it";
  const preview = (name: string) => {
    if (!viewed) return;
    editCall("open_viewer_window", { path: viewed, clip: name }).catch((e) => setErr(String(e)));
  };

  async function swap(slot: Slot, to: string | null, from?: Clip) {
    setErr("");
    try {
      await editCall("anim_swap", { graph, original: slot.clip, new: to, embedded: from?.embedded ?? null, skeleton: skeleton || null });
      await Promise.all([loadView(), loadGraphs(), refreshEdits()]);
      setPickFor(null);
    } catch (e) {
      setErr(String(e));
    }
  }

  async function setLoop(slot: Slot, on: boolean) {
    setErr("");
    try {
      await editCall("anim_loop", { graph, slot: slot.index, on });
      await Promise.all([loadView(), loadGraphs(), refreshEdits()]);
    } catch (e) {
      setErr(String(e));
    }
  }

  async function soften(c: Clip, on: boolean) {
    setErr("");
    setSoftening(c.clip);
    try {
      await editCall("anim_soften", { skeleton, clip: c.clip, on, embedded: c.embedded });
      setClips(await editCall("anim_clips", { skeleton, model: viewed }));
      await refreshEdits();
    } catch (e) {
      setErr(String(e));
    } finally {
      setSoftening(null);
    }
  }

  async function revertAll() {
    const dropped = await editCall("anim_revert", { graph: null });
    setErr("");
    if (dropped.length) setLost((cur) => [...new Set([...cur, ...dropped])]);
    await reload().catch(fail);
  }

  const menu = useMemo(() => graphGroups(graphs ?? []), [graphs]);
  const shown = useMemo(() => {
    const q = query.trim().toLowerCase();
    return q ? clips.filter((c) => c.name.toLowerCase().includes(q) || words(c.name).toLowerCase().includes(q)) : clips;
  }, [clips, query]);
  // Clips of this skeleton kept in another character's folder are listed apart.
  const home = useMemo(() => homeFolder(clips), [clips]);
  const groups = useMemo(() => {
    const own = shown.filter((c) => clipFolder(c.clip) === home);
    const shared = shown.filter((c) => clipFolder(c.clip) !== home);
    return clips.every((c) => clipFolder(c.clip) === home) ? [{ title: "", list: shown }] : [{ title: "Own", list: own }, { title: "Shared", list: shared }].filter((g) => g.list.length);
  }, [clips, shown, home]);

  const stopped = err === READ_CANCELLED;
  // Nothing reads again by itself after a cancel.
  const tryAgain = <button className="small-btn" onClick={readAll}>Try again</button>;
  const errLine = err && (stopped ? <p className="muted">{err} {tryAgain}</p> : <p className="vfx-err">{err}</p>);
  if (stopped && !heroes) return <div style={{ padding: 20 }}>{errLine}</div>;
  if (err && !heroes) return <p className="vfx-err" style={{ padding: 20 }}>Could not read animations: {err}</p>;
  if (!heroes) return <p className="muted" style={{ padding: 20 }}>Reading every hero's animations from the game. This can take a while the first time…</p>;
  if (!heroes.length) return <p className="muted" style={{ padding: 20 }}>No hero animation graphs found. Link the game VPK in the VPK Browser.</p>;

  const g = menu.flatMap((x) => x.list).find((x) => x.path === graph);
  const others = (x: GraphRow) => x.shared.map((v) => heroLabel(v, heroNames)).join(", ");
  const noGraphs = graphs?.length === 0;
  // A menu slot shows the hero by itself, so a clip that only adds motion cannot play there.
  const refused = (c: Clip) => !!pickFor && c.additive && !!view?.own_pose.includes(pickFor.index);
  const slots = view?.info.slots ?? [];
  // Some slots hand over to another graph, which has a row of its own.
  const playing = slots.filter((s) => s.clip.endsWith(".vnmclip"));

  return (
    <div className="vfx anim">
      <aside className="vfx-list">
        <div className="step-head"><span className="step-n">1</span> Pick a hero</div>
        <select value={hero} onChange={(e) => (setHero(e.target.value), rememberHero(e.target.value, heroNames))}>
          {heroes.map((x) => (
            <option key={x.variation} value={x.variation}>
              {heroLabel(x.variation, heroNames)}
              {x.in_mod ? "  (your mod)" : ""}
              {x.unread?.length ? "  (could not be read in full)" : ""}
            </option>
          ))}
        </select>
        {h && !h.model && <p className="muted small">No model found for this hero, so preview is off.</p>}
        {h?.cameras?.changed.length ? (
          <p className="muted small" title={h.cameras.changed.join(", ")}>
            {h.cameras.skipped.length ? "Your mod moved this hero's menu camera. Some of its points are back as the game has them." : "This hero's menu camera was moved by your mod. It is back as the game has it."}
          </p>
        ) : null}
        {h?.cameras?.skipped.length ? (
          <p className="vfx-err small" title={h.cameras.skipped.join("\n")}>
            {h.cameras.skipped.length} camera point{h.cameras.skipped.length === 1 ? "" : "s"} could not be put back fully, so the hero may stand differently in the menus.
          </p>
        ) : null}
        {h?.cameras?.skipped.length ? (
          <details className="muted small">
            <summary>Which points</summary>
            {h.cameras.skipped.map((x) => <div key={x}>{x}</div>)}
          </details>
        ) : null}
        {h?.cameras?.unread?.length ? <p className="vfx-err small" title={h.cameras.unread.join("\n")}>Some camera points of this model could not be checked.</p> : null}
        {h?.cameras?.error && <p className="vfx-err small">Could not check the menu camera: {h.cameras.error}.</p>}
        <div className="step-head" style={{ marginTop: 8 }}><span className="step-n">2</span> Pick when it plays</div>
        <ul>
          {menu.map((group) => (
            <Fragment key={group.title}>
              <li className="anim-group muted small">{group.title}</li>
              {group.list.map((x) => (
                <li key={x.path}>
                  <button className={"vfx-file" + (x.path === graph ? " active" : "")} onClick={() => setGraph(x.path)} title={x.path}>
                    <span className="vfx-file-name">{x.label}</span>
                    {x.shared.length > 0 && <span className="tag" title={`Also changes ${others(x)}`}>shared</span>}
                    {x.edited > 0 && <span className="tag warn">{x.edited} changed</span>}
                  </button>
                </li>
              ))}
            </Fragment>
          ))}
        </ul>
      </aside>

      <main className="vfx-main">
        <div className="vfx-head">
          <h2>{g ? g.label : noGraphs ? "No animations to change" : "Reading this hero's animations…"}</h2>
          <span className="muted small">{graph}</span>
        </div>
        {g && g.shared.length > 0 && <p className="small anim-note">The game plays the same animations for {others(g)}, so a change here changes {g.shared.length === 1 ? "that hero" : "those heroes"} too.</p>}
        {!pickFor && errLine}
        {h?.unread?.length ? (
          <div className="vfx-err small">
            Could not read {noGraphs ? "this hero's animations" : "all of this hero's animations"}:
            <ul>{h.unread.map((x) => <li key={x.path}>{`${x.path}: ${x.why}`}</li>)}</ul>
          </div>
        ) : null}
        {lost.length > 0 && (
          <div className="vfx-err small">
            A change to the menu cameras dropped physics you had tuned:
            <ul>{lost.map((x) => <li key={x}>{x}</li>)}</ul>
            <button className="small-btn" onClick={() => setLost([])}>OK</button>
          </div>
        )}

        <div className="vfx-card">
          <div className="step-head"><span className="step-n">3</span> What plays where</div>
          {playing.length === 0 ? (
            <p className="muted small">{view ? "This graph plays no clips of its own." : noGraphs ? (h?.unread?.length ? "Nothing to show: the files that say it could not be read." : "The game has no animation graph for this hero.") : "Reading what plays where…"}</p>
          ) : (
            <table className="vfx-table anim-table">
              <thead>
                <tr><th>Screen / state</th><th>Plays</th><th /></tr>
              </thead>
              <tbody>
                {playing.map((s) => {
                  const now = view?.swaps[s.clip] ?? s.clip;
                  const swapped = now !== s.clip;
                  const screens = [...new Set(s.used_by.map(screenOf))];
                  return (
                    <tr key={s.index} className={pickFor?.index === s.index ? "anim-picking" : ""}>
                      <td>
                        <div className="anim-screens">
                          {screens.length ? screens.map((x) => <span key={x} className="tag">{x}</span>) : <span className="muted small">not named</span>}
                        </div>
                      </td>
                      <td>
                        <b>{words(clipName(now))}</b>
                        {swapped && <div className="muted small">was {words(clipName(s.clip))}</div>}
                        {(() => {
                          const c = clipAt(now);
                          if (!c || c.head_turn == null) return null;
                          if (c.softened) return <div className="small ok-text">Neck twist softened (head turn now {Math.round(c.head_turn)}°)</div>;
                          if (c.head_turn < BIG_TURN) return null;
                          return (
                            <div className="small anim-warn">
                              Turns the head {Math.round(c.head_turn)}°, a bare neck will twist.{" "}
                              <button className="link-btn" disabled={!!softening} onClick={() => soften(c, true)}>{softening === c.clip ? "Softening…" : "Soften neck twist"}</button>
                            </div>
                          );
                        })()}
                      </td>
                      <td className="anim-actions">
                        {(() => {
                          const loops = view?.loops?.[String(s.index)] ?? s.looping;
                          // Slots mixed by one blend loop together, so the choice reaches them too.
                          const along = s.linked.map((i) => words(clipName(view?.swaps[slots[i].clip] ?? slots[i].clip)));
                          const also = along.length ? ` The game blends it with ${along.join(", ")}, so ${along.length === 1 ? "that one changes" : "those change"} too.` : "";
                          return (
                            <><button
                              className={"anim-loop" + (loops ? " on" : "")}
                              title={(loops ? "Starts over when it ends. Click to play it once and hold the last frame." : "Plays once and holds the last frame. Click to make it loop.") + also}
                              onClick={() => setLoop(s, !loops)}
                            >
                              <Repeat size={14} /> {loops ? "Loops" : "Plays once"}
                            </button>
                            {along.length > 0 && (
                              <span className="muted small" title={also.trim()}>
                                with {along.length === 1 ? along[0] : `${along.length} others`}
                              </span>
                            )}</>
                          );
                        })()}
                        <button
                          title={clipAt(now)?.viewable === false ? NO_VIEW : "Play this in the 3D viewer"}
                          disabled={!viewed || clipAt(now)?.viewable === false}
                          onClick={() => preview(clipAt(now)?.embedded ?? clipName(now))}
                        >
                          <Eye size={14} /> Preview
                        </button>
                        <button className={pickFor?.index === s.index ? "primary" : ""} onClick={() => setPickFor(pickFor?.index === s.index ? null : s)}>
                          <Shuffle size={14} /> Change
                        </button>
                        {swapped && (
                          <button title="Play the original clip again" onClick={() => swap(s, null)}>
                            <Undo2 size={14} /> Put back
                          </button>
                        )}
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          )}
          {pickFor && pickFor.used_by.length > 1 && (
            <p className="small anim-note">
              This clip is shared: changing it changes {[...new Set(pickFor.used_by.map(screenOf))].join(", ")} together.
            </p>
          )}
        </div>


        <div className="vfx-card">
          <div className="step-head">
            <span className="step-n">4</span>
            {pickFor
              ? `Choose a new clip for ${[...new Set(pickFor.used_by.map(screenOf))].join(", ") || "this slot"}`
              : h && skeleton && h.skeleton !== skeleton
                ? `Animations of ${heroLabel(hero, heroNames)}'s helper (${clips.length})`
                : `All of ${heroLabel(hero, heroNames)}'s animations (${clips.length})`}
          </div>
          {pickFor && errLine}
          <input className="anim-search" placeholder="Search animations (idle, select, taunt…)" value={query} onChange={(e) => setQuery(e.target.value)} />
          <p className="muted small anim-note">{SOFTEN_HELP}</p>
          <p className="muted small anim-note">
            Only clips made for this hero's skeleton fit it. "Old format" ones are older animations kept inside the hero's model; picking
            one turns it into a clip file in your mod. Clips marked additive only add motion on top of another pose.
          </p>
          <div className="anim-clips">
            {groups.map((g) => (
              <Fragment key={g.title}>
                {g.title && (
                  <div className="anim-group muted small">
                    {g.title === "Own"
                      ? `${heroLabel(hero, heroNames)}'s own (${g.list.length})`
                      : `Shared: made for the same skeleton, kept with ${[...new Set(g.list.map((c) => words(clipFolder(c.clip))))].join(", ")} (${g.list.length})`}
                  </div>
                )}
                {g.list.map((c) => {
                  const current = pickFor && (view?.swaps[pickFor.clip] ?? pickFor.clip).toLowerCase() === c.clip.toLowerCase();
                  return (
                    <div key={c.clip} className={"anim-clip" + (current ? " on" : "")}>
                      <span className="anim-clip-name" title={c.clip}>{words(c.name)}</span>
                      {c.additive && <span className="tag warn" title="Adds on top of another pose; looks odd on its own">additive</span>}
                      {c.embedded && (
                        <span className="tag" title="An older animation stored inside the hero's model. Using it turns it into a clip file that goes into your mod.">
                          old format
                        </span>
                      )}
                      {c.softened ? (
                        <button className="tag ok anim-tagbtn" title="Neck twist softened. Click to put the original back." disabled={!!softening} onClick={() => soften(c, false)}>
                          {softening === c.clip ? "Putting back…" : "softened ×"}
                        </button>
                      ) : c.additive ? null : (
                        <button
                          className={"anim-soften" + (c.head_turn != null && c.head_turn >= BIG_TURN ? " warn" : "")}
                          title={SOFTEN_HELP}
                          disabled={!!softening}
                          onClick={() => soften(c, true)}
                        >
                          {softening === c.clip ? "Softening…" : softenLabel(c.head_turn)}
                        </button>
                      )}
                      <span className="muted small">{c.duration.toFixed(1)}s</span>
                      <button disabled={!viewed || !c.viewable} onClick={() => preview(c.embedded ?? c.name)} title={c.viewable ? "Play in the 3D viewer" : NO_VIEW}>
                        <Eye size={14} />
                      </button>
                      {pickFor && (
                        <button
                          className="primary"
                          disabled={!!current || refused(c)}
                          title={refused(c) ? "Only adds motion on top of another animation, so it can't play here by itself." : undefined}
                          onClick={() => swap(pickFor, c.clip, c)}
                        >
                          {current ? "Playing" : "Use this"}
                        </button>
                      )}
                    </div>
                  );
                })}
              </Fragment>
            ))}
            {!shown.length && <p className="muted small">{noClips ? "The game has no animation files made for this one, so there is nothing to pick here." : clips.length ? "No animation matches." : noGraphs && h?.unread?.length ? "Nothing to list: the hero's animation files could not be read." : "Reading the list of animations…"}</p>}
          </div>
        </div>

        <div className="vfx-card">
          <div className="step-head"><span className="step-n">5</span> Try it in the game</div>
          <p className="small" style={{ marginTop: 0 }}>
            {edits ? `${edits} animation change${edits === 1 ? "" : "s"} waiting to be packed. ` : "No animation changes yet. "}
            {edits > 0 && (
              <button className="link-btn" onClick={revertAll}>
                <RotateCcw size={12} /> Undo all animation changes
              </button>
            )}
          </p>
          <GameTest refresh={bump} bare />
        </div>
      </main>
    </div>
  );
}

