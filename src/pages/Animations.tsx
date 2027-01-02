import { useEffect, useMemo, useRef, useState } from "react";
import { invokeAsEdit, notifyEdits, useExternalEdits } from "../lib/edits";
import { editCall } from "../lib/editCall";
import type { AnimClip as Clip, AnimGraphRow as GraphRow, AnimGraphView as GraphView, AnimHero, GraphSlot as Slot } from "../lib/commands.gen";
import { heroLabel, heroNames as readHeroNames, rememberedHero, rememberHero, useHeroNames } from "../lib/heroes";
import { clipFolder, clipName, graphGroups, homeFolder, screenOf, words, softenLabel, SOFTEN_HELP } from "../lib/animNames";
import { ArrowLeft, Check, ExternalLink, FileClock, ListVideo, Loader2, Shuffle, SquareStack, TriangleAlert, Undo2 } from "lucide-react";
import ClipStage from "../components/ClipStage";
import FindBox from "../components/FindBox";
import HeroPick from "../components/HeroPick";
import { toast } from "../lib/toast";
import { blame, wasCancelled } from "../lib/jobs";
import { useSaidHere } from "../lib/saidHere";
import { latest } from "../lib/latest";
import "./animations.css";

/** Head turns past this twist a bare neck visibly (most gameplay clips stay under 25°). */
const BIG_TURN = 45;

/** The row of the list that shows every animation instead of a moment of the game. */
const ALL = "*";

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
  /** The picked place in the graph, by its number. */
  const [at, setAt] = useState<number | null>(null);
  /** Another animation is being chosen for it. */
  const [choosing, setChoosing] = useState(false);
  /** The animation looked at in the list of all of them. */
  const [look, setLook] = useState<string | null>(null);
  const [query, setQuery] = useState("");
  const [err, setErr] = useState("");
  const [edits, setEdits] = useState(0);
  /** Counts what changed the mod, so the picture plays what is there now. */
  const [bump, setBump] = useState(0);
  // Physics changes a camera repair took along, shown until the creator has read them.
  const [lost, setLost] = useState<string[]>([]);
  const [softening, setSoftening] = useState<string | null>(null);

  const h = heroes?.find((x) => x.variation === hero) ?? null;

  // Build the hero's model in the background, so it shows at once.
  useEffect(() => {
    if (h?.model) editCall("model_prepare", { path: h.model }).catch(() => {});
  }, [h?.model]);

  // Moved menu cameras are only looked at here: putting them back is the creator's choice.
  const asked = useRef(latest()).current;
  const said = useSaidHere(active);
  const mod = useRef(epoch);
  mod.current = epoch;
  const loadHeroes = async () => {
    const newest = asked();
    said.forget("animations");
    // A read that was overtaken has nothing to say, not even that it failed.
    const hs = await editCall("anim_heroes", { repair: [] }).catch((e) => {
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
    // Another mod: what is listed belongs to the last one, and it may be for another hero.
    setHeroes(null);
    setHero("");
    setGraphs(null);
    setGraph("");
    setView(null);
    setLost([]);
    readAll();
  }, [epoch]);

  const heroNames = useHeroNames();
  // A slow answer for the hero or the moment before this one is not shown.
  const heroNow = useRef(hero);
  heroNow.current = hero;
  const graphNow = useRef(graph);
  graphNow.current = graph;
  const loadGraphs = () =>
    hero
      ? editCall("anim_graphs", { variation: hero }).then((gs) => {
          if (heroNow.current !== hero) return;
          setGraphs(gs);
          setGraph((cur) => (cur === ALL || gs.some((g) => g.path === cur) ? cur : (gs.find((g) => g.name === "hero_ui") ?? gs[0])?.path ?? ""));
        })
      : Promise.resolve();

  useEffect(() => {
    setChoosing(false);
    if (!h) return;
    loadGraphs().catch((e) => setErr(String(e)));
  }, [hero, heroes]);

  // A hero's helper (a bird, a turret) moves with its own skeleton, and only its own clips play on it.
  const all = graph === ALL;
  const skeleton = (all ? h?.skeleton : view?.info.skeleton) ?? "";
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

  const loadView = () => (graph && !all ? editCall("anim_graph", { path: graph }).then((v) => (graphNow.current === graph ? setView(v) : undefined)) : Promise.resolve(setView(null)));
  useEffect(() => {
    setChoosing(false);
    loadView().catch((e) => setErr(String(e)));
  }, [graph, heroes]);
  useEffect(() => void (setAt(null), setLook(null), setQuery("")), [graph, hero]);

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
  /** In a window of its own, with every animation of the model. */
  const enlarge = (name: string | null) => {
    if (!viewed) return;
    editCall("open_viewer_window", { path: viewed, clip: name }).catch((e) => setErr(String(e)));
  };

  async function swap(slot: Slot, to: string | null, from?: Clip) {
    setErr("");
    try {
      await editCall("anim_swap", { graph, original: slot.clip, new: to, embedded: from?.embedded ?? null, skeleton: skeleton || null });
      await Promise.all([loadView(), loadGraphs(), refreshEdits()]);
      setChoosing(false);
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

  /** The menu camera of this hero as the game has it. */
  async function straighten() {
    if (!h?.model) return;
    setErr("");
    try {
      const path = h.model;
      const hs = await invokeAsEdit("put the menu camera back", (call) => call<AnimHero[]>("anim_heroes", { repair: [path] }));
      const gone = hs.flatMap((x) => x.physics_dropped ?? []);
      if (gone.length) setLost((cur) => [...new Set([...cur, ...gone])]);
      toast("The menu camera is back as the game has it.");
      notifyEdits();
      await reload();
    } catch (e) {
      fail(e);
    }
  }

  async function revertAll() {
    setErr("");
    const dropped = await editCall("anim_revert", { graph: null }).catch(fail);
    if (!dropped) return;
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
  const row = useRef<HTMLButtonElement>(null);
  useEffect(() => void row.current?.scrollIntoView({ block: "nearest" }), [look, choosing]);

  const stopped = err === READ_CANCELLED;
  // Nothing reads again by itself after a cancel.
  const tryAgain = <button className="small-btn" onClick={readAll}>Try again</button>;
  const errLine = err && (stopped ? <p className="muted">{err} {tryAgain}</p> : <p className="an-bad">{err}</p>);
  if (stopped && !heroes) return <div className="lib-none">{errLine}</div>;
  if (err && !heroes) return <p className="an-bad lib-none">Could not read animations: {err}</p>;
  if (!heroes)
    return (
      <div className="lib-none">
        <Loader2 size={24} className="spin" />
        <p>Reading every hero's animations from the game. The first time takes a while.</p>
      </div>
    );
  if (!heroes.length)
    return (
      <div className="lib-none">
        <b>No animations found</b>
        <p>Deadforge reads them from the game. Check in Settings that it knows where Deadlock is.</p>
      </div>
    );

  const hName = heroLabel(hero, heroNames);
  const g = menu.flatMap((x) => x.list).find((x) => x.path === graph);
  const others = (x: GraphRow) => x.shared.map((v) => heroLabel(v, heroNames)).join(", ");
  const noGraphs = graphs?.length === 0;
  const slots = view?.info.slots ?? [];
  // Some slots hand over to another graph, which has a row of its own.
  const playing = slots.filter((s) => s.clip.endsWith(".vnmclip"));
  const place = playing.find((s) => s.index === at) ?? playing[0] ?? null;
  const nowOf = (s: Slot) => view?.swaps[s.clip] ?? s.clip;
  const screensOf = (s: Slot) => [...new Set(s.used_by.map(screenOf))];
  const loopsOf = (s: Slot) => view?.loops?.[String(s.index)] ?? s.looping;
  // A menu slot shows the hero by itself, so a clip that only adds motion cannot play there.
  const refused = (c: Clip) => choosing && !!place && c.additive && !!view?.own_pose.includes(place.index);

  const listing = all || choosing;
  const isNow = (c: Clip) => !!place && !all && nowOf(place).toLowerCase() === c.clip.toLowerCase();
  const lookAt = listing ? (look ?? (choosing && place ? nowOf(place) : (clips.find((c) => /idle/.test(c.name) && !c.additive) ?? null)?.clip ?? null)) : place && nowOf(place);
  const seen = lookAt ? clipAt(lookAt) : undefined;
  const stageClip = lookAt ? (seen?.embedded ?? clipName(lookAt)) : null;
  const cam = h?.cameras;

  const neck = (c: Clip) =>
    c.softened ? (
      <button disabled={!!softening} title="The head turn of this animation is spread over the neck. Press to put the original back." onClick={() => void soften(c, false)}>
        <Undo2 size={15} /> {softening === c.clip ? "Putting back…" : "Put the neck back"}
      </button>
    ) : c.additive ? null : (
      <button disabled={!!softening} title={SOFTEN_HELP} onClick={() => void soften(c, true)}>
        {softening === c.clip ? "Softening…" : softenLabel(c.head_turn)}
      </button>
    );
  const twist = (c?: Clip) => !!c && !c.softened && c.head_turn != null && c.head_turn >= BIG_TURN;
  const step = (e: React.KeyboardEvent) => {
    const by = e.key === "ArrowDown" ? 1 : e.key === "ArrowUp" ? -1 : 0;
    const order = groups.flatMap((x) => x.list);
    if (!by || !order.length) return;
    e.preventDefault();
    const i = order.findIndex((c) => c.clip === lookAt);
    setLook(order[Math.max(0, Math.min(order.length - 1, i + by))].clip);
  };

  return (
    <div className="an">
      <aside className="an-list">
        <HeroPick
          heroes={heroes.map((x) => ({ id: x.variation, note: x.unread?.length ? "could not be read in full" : x.in_mod ? "changed by your mod" : undefined }))}
          value={hero}
          onPick={(id) => id && (setHero(id), rememberHero(id, heroNames))}
        />
        <nav aria-label="When it plays">
          <button className={"an-moment" + (all ? " on" : "")} aria-current={all || undefined} onClick={() => setGraph(ALL)}>
            <ListVideo size={16} />
            <span>All animations</span>
          </button>
          {menu.map((group) => (
            <section key={group.title}>
              <h3>{group.title}</h3>
              {group.list.map((x) => (
                <button key={x.path} className={"an-moment" + (x.path === graph ? " on" : "")} aria-current={x.path === graph || undefined} onClick={() => setGraph(x.path)} title={x.shared.length ? `${x.path}\nAlso changes ${others(x)}` : x.path}>
                  <span>{x.label}</span>
                  {x.edited > 0 && <em title={`${x.edited} changed`}>{x.edited}</em>}
                </button>
              ))}
            </section>
          ))}
        </nav>
        {edits > 0 && (
          <footer>
            <span>{edits === 1 ? "1 change" : `${edits} changes`}</span>
            <button className="small-btn" title="Take back every animation change in your mod" onClick={() => void revertAll()}>
              Undo all
            </button>
          </footer>
        )}
      </aside>

      <section className="an-stage" aria-label="Preview">
        {viewed ? (
          <ClipStage
            model={viewed}
            clip={seen?.viewable === false ? null : stageClip}
            loop={!listing && place ? loopsOf(place) : undefined}
            version={`${epoch}/${bump}`}
            active={active}
            note={seen?.viewable === false ? "This hero's model does not have this animation, so it cannot be shown here." : seen?.additive ? "In the game this plays over another animation. Here it plays by itself." : null}
            after={
              <button className="icon-btn" title="Open in a window of its own" aria-label="Open in a window of its own" onClick={() => enlarge(stageClip)}>
                <ExternalLink size={16} />
              </button>
            }
          />
        ) : (
          h && !h.model && <div className="mp-busy">No model was found for this hero, so its animations cannot be shown.</div>
        )}
        <div className="an-notes">
          {cam?.waiting && (
            <div className="lib-note">
              <TriangleAlert size={16} />
              <span title={cam.changed.join("\n")}>Your mod moved this hero's menu camera, so the hero may stand in the wrong place in the menus.</span>
              <button className="small-btn" onClick={() => void straighten()}>
                Put it back
              </button>
            </div>
          )}
          {!cam?.waiting && !!cam?.skipped.length && (
            <div className="lib-note bad">
              <TriangleAlert size={16} />
              <span title={cam.skipped.join("\n")}>
                {cam.skipped.length} camera point{cam.skipped.length === 1 ? "" : "s"} could not be put back fully, so the hero may stand differently in the menus.
              </span>
            </div>
          )}
          {!!cam?.unread?.length && (
            <div className="lib-note bad" title={cam.unread.join("\n")}>
              Some camera points of this model could not be checked.
            </div>
          )}
          {cam?.error && <div className="lib-note bad">Could not check the menu camera: {cam.error}.</div>}
          {lost.length > 0 && (
            <div className="lib-note bad">
              <TriangleAlert size={16} />
              <span>{["Putting the camera back dropped physics you had tuned:", ...lost].join("\n")}</span>
              <button className="small-btn" onClick={() => setLost([])}>
                OK
              </button>
            </div>
          )}
        </div>
      </section>

      <aside className="an-side">
        <header>
          {choosing && (
            <button className="icon-btn" title="Back" aria-label="Back" onClick={() => (setChoosing(false), setLook(null))}>
              <ArrowLeft size={17} />
            </button>
          )}
          <div>
            <h2>{choosing ? "Choose another animation" : all ? "All animations" : g ? g.label : noGraphs ? "No animations to change" : "Reading this hero's animations…"}</h2>
            {choosing && place && <p>for {screensOf(place).join(", ") || "this place"}</p>}
            {!choosing && !!g?.shared.length && <p>Shared with {others(g)}: a change here changes {g.shared.length === 1 ? "that hero" : "them"} too.</p>}
            {all && h && <p>{clips.length ? `${clips.length} fit ${hName}. Click one to see it.` : ""}</p>}
          </div>
        </header>
        {errLine}
        {h?.unread?.length ? (
          <div className="an-unread">
            <p>Could not read {noGraphs ? "this hero's animations" : "all of this hero's animations"}:</p>
            <ul>{h.unread.map((x) => <li key={x.path}>{`${x.path}: ${x.why}`}</li>)}</ul>
          </div>
        ) : null}

        {listing ? (
          <>
            <FindBox value={query} onChange={setQuery} label="Search animations" placeholder="Search animations" shortcut />
            <div className="an-clips" onKeyDown={step}>
              {groups.map((x) => (
                <section key={x.title}>
                  {x.title && (
                    <h3 title={x.title === "Shared" ? `Made for the same skeleton, kept with ${[...new Set(x.list.map((c) => words(clipFolder(c.clip))))].join(", ")}` : undefined}>
                      {x.title === "Own" ? `${hName}'s own` : "Shared with other heroes"}
                    </h3>
                  )}
                  {x.list.map((c) => (
                    <button
                      key={c.clip}
                      data-clip
                      ref={c.clip === lookAt ? row : undefined}
                      className={"an-clip" + (c.clip === lookAt ? " on" : "") + (refused(c) ? " no" : "")}
                      aria-current={c.clip === lookAt || undefined}
                      title={c.clip}
                      onClick={() => setLook(c.clip)}
                      onDoubleClick={() => choosing && place && !isNow(c) && !refused(c) && void swap(place, c.clip, c)}
                    >
                      <span className="an-name">{words(c.name)}</span>
                      {choosing && isNow(c) && <Check size={15} aria-label="Plays now" />}
                      {twist(c) && <TriangleAlert size={14} className="warn" aria-label={`Turns the head ${Math.round(c.head_turn!)}°, so a bare neck will twist`} />}
                      {c.additive && <SquareStack size={14} aria-label="Only adds motion on top of another animation" />}
                      {c.embedded && <FileClock size={14} aria-label="An older animation from inside the hero's model. Using it makes a clip file of it in your mod" />}
                      <small>{c.duration.toFixed(1)} s</small>
                    </button>
                  ))}
                </section>
              ))}
              {!shown.length && (
                <p className="an-none">
                  {noClips ? "The game has no animation files made for this one, so there is nothing to pick here." : clips.length ? "No animation matches." : noGraphs && h?.unread?.length ? "Nothing to list: the hero's animation files could not be read." : "Reading the list of animations…"}
                </p>
              )}
            </div>
            {seen && (
              <footer>
                {twist(seen) && <p>It turns the head {Math.round(seen.head_turn!)}°, so a bare neck will twist.</p>}
                {refused(seen) && <p>It only adds motion on top of another animation, so it can't play here by itself.</p>}
                <div>
                  {choosing && place && (
                    <button className="primary" disabled={isNow(seen) || refused(seen)} onClick={() => void swap(place, seen.clip, seen)}>
                      {isNow(seen) ? "Plays now" : "Use this one"}
                    </button>
                  )}
                  {neck(seen)}
                </div>
              </footer>
            )}
          </>
        ) : (
          <div className="an-slots">
            {playing.length === 0 ? (
              <p className="an-none">{view ? "This part of the game plays no animations of its own." : noGraphs ? (h?.unread?.length ? "Nothing to show: the files that say it could not be read." : "The game has no animation graph for this hero.") : "Reading what plays where…"}</p>
            ) : (
              playing.map((s) => {
                const now = nowOf(s);
                const swapped = now !== s.clip;
                const screens = screensOf(s);
                const on = s === place;
                const c = clipAt(now);
                const loops = loopsOf(s);
                // Slots mixed by one blend loop together, so the choice reaches them too.
                const along = s.linked.map((i) => words(clipName(nowOf(slots[i]))));
                return (
                  <div key={s.index} className={"an-slot" + (on ? " on" : "")}>
                    <button className="an-slot-head" data-clip aria-expanded={on} onClick={() => setAt(s.index)}>
                      <span className="an-name">{screens.length ? screens.slice(0, 3).join(", ") + (screens.length > 3 ? ` and ${screens.length - 3} more` : "") : "Not named in the game"}</span>
                      <small>{words(clipName(now))}</small>
                      {swapped && <i title="Changed" />}
                      {twist(c) && <TriangleAlert size={14} className="warn" aria-label="A bare neck will twist" />}
                    </button>
                    {on && (
                      <div className="an-slot-body">
                        {swapped && <p>Was {words(clipName(s.clip))}.</p>}
                        {screens.length > 1 && <p>One animation for {screens.length} places: {screens.join(", ")}.</p>}
                        {twist(c) && <p className="warn">It turns the head {Math.round(c!.head_turn!)}°, so a bare neck will twist.</p>}
                        <div>
                          <button className="primary" onClick={() => (setChoosing(true), setLook(null), setQuery(""))}>
                            <Shuffle size={15} /> Change
                          </button>
                          {swapped && (
                            <button title="Play the original animation again" onClick={() => void swap(s, null)}>
                              <Undo2 size={15} /> Put back
                            </button>
                          )}
                          {c && (twist(c) || c.softened) && neck(c)}
                        </div>
                        <label className="pop-check" title={along.length ? `The game blends it with ${along.join(", ")}, so ${along.length === 1 ? "that one changes" : "those change"} too` : "Off: it plays once and holds its last frame"}>
                          <input type="checkbox" checked={loops} onChange={() => void setLoop(s, !loops)} /> Repeats in the game
                        </label>
                      </div>
                    )}
                  </div>
                );
              })
            )}
          </div>
        )}
      </aside>
    </div>
  );
}
