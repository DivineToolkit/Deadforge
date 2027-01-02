// An effect before and after a recolor, played by the game's rules as on the Effects page.
import { useEffect, useRef, useState } from "react";
import type { EffectScene } from "../effects/scene";
import { changesNothing, type Recolor } from "../vfx/color";
import { planInside, planNow } from "../vfx/open";
import { hiddenOf } from "../vfx/effectList";
import { afterLine, lineOf, noteOf, Watch, type Note } from "../vfx/notes";
import { ahead, catchUp, colorsOf, type Colors, type Plan } from "../vfx/plan";
import { Side } from "../vfx/side";

type Props = {
  /** A `.vpcf_c` path of the open mod or the game. */
  path: string;
  recolor: Recolor;
  /** Shows the effect as it was on the left. */
  compare: boolean;
  zoom: number;
  playing: boolean;
  /** Another number starts it over. */
  restart: number;
  /** What was found for `path` and `version`. */
  onFiles: (found: { path: string; version: string; paths: string[]; drawn: string[]; ends: number; unread: number }) => void;
  /** Effects already changed in the mod: shown as they are now until `recolor` changes something. */
  edits: ReadonlyMap<string, { hidden?: boolean }>;
  /** Another text when the files are others: another mod, or a change of the effect editor. */
  version: string;
  /** Files of the effect that keep their colors. */
  keep: ReadonlySet<string>;
};

type State = { path: string; dealt: boolean };
/** Of the two pictures, the one before first. */
type Two<T> = [T, T];
const NO_NOTES: Two<Note | null> = [null, null];
/** Milliseconds before a word is said about colours that are on their way. */
const LATE = 400;
const text = (e: unknown) => String(e instanceof Error ? e.message : e);

export default function EffectPreview({ path, recolor, compare, zoom, playing, restart, onFiles, edits, version, keep }: Props) {
  const wrap = useRef<HTMLDivElement>(null);
  const hosts = [useRef<HTMLDivElement>(null), useRef<HTMLDivElement>(null)];
  const sides = useRef<{ before: Side; after: Side } | null>(null);
  const [near, setNear] = useState(false);
  const [plan, setPlan] = useState<Plan | null>(null);
  const [state, setState] = useState<State | null>(null);
  const [fault, setFault] = useState<string | null>(null);
  /** Why the last colours are not shown. */
  const [refused, setRefused] = useState<string | null>(null);
  /** New colours that take a while to come. */
  const [late, setLate] = useState(false);
  const [notes, setNotes] = useState(NO_NOTES);
  const note = (i: number, n: Note | null) => setNotes((was) => (i ? [was[0], n] : [n, was[1]]));
  const [empty, setEmpty] = useState<Two<boolean>>([false, false]);
  const now = useRef({ playing, compare, zoom });
  now.current = { playing, compare, zoom };
  /** The one that was turned last; the other looks from the same place. */
  const lead = useRef<"before" | "after">("before");
  /** The view is the person's own. */
  const turned = useRef(false);
  const visible = useRef(false);
  const [stale, setStale] = useState(false);

  // Nothing is opened before it is on the screen.
  useEffect(() => {
    const io = new IntersectionObserver((es) => {
      visible.current = es[es.length - 1].isIntersecting;
      if (visible.current) setNear(true);
    });
    io.observe(wrap.current!);
    return () => io.disconnect();
  }, []);

  useEffect(() => {
    let made: Side[] = [];
    try {
      for (const h of hosts) made.push(new Side(h.current!));
    } catch (e) {
      made.forEach((s) => s.dispose());
      setFault(`The picture cannot be drawn on this computer: ${text(e)}`);
      return;
    }
    const [before, after] = made;
    sides.current = { before, after };
    let [frame, last] = [0, performance.now()];
    const watches = made.map(() => new Watch());
    const run = (t: number) => {
      frame = requestAnimationFrame(run);
      const passed = Math.min(0.1, (t - last) / 1000);
      last = t;
      if (!visible.current) return;
      const [a, b] = [before.player, after.player];
      const held = a && b && ahead(a, b);
      for (const s of made) {
        if (!s.player) continue;
        s.player.playing = now.current.playing;
        if (s.player.advance(held && s === before ? 0 : passed)) s.scene.show(s.player.frame);
        if (s.player.fault) setFault(s.player.fault);
      }
      setStale((now.current.compare ? made : [after]).some((s) => s.player?.stale));
      const [e, f] = made.map((s, i) => watches[i].see(s.player?.frame ?? null, passed));
      setEmpty((was) => (was[0] === e && was[1] === f ? was : [e, f]));
      if (a && b) {
        // The one before sets the time, also when it is not shown.
        b.loop = false;
        const to = catchUp(a, b);
        if (to != null) b.seek(to);
      }
      const [first, other]: EffectScene[] = lead.current === "before" ? [before.scene, after.scene] : [after.scene, before.scene];
      other.follow(first);
      if (now.current.compare) before.scene.draw();
      after.scene.draw();
    };
    frame = requestAnimationFrame(run);
    return () => {
      cancelAnimationFrame(frame);
      sides.current = null;
      made.forEach((s) => s.dispose());
      made = [];
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // What plays: the effect alone, then inside the one that starts it, once that is known.
  useEffect(() => {
    if (!near) return;
    let live = true;
    setPlan(null);
    setState(null);
    setFault(null);
    void (async () => {
      const first = await planNow(path, version);
      if (!live) return;
      setPlan(first);
      onFiles({ path, version, paths: first.files, drawn: first.drawn, ends: first.ends, unread: first.unread });
      if (first.path !== path) return;
      const inside = await planInside(path, version).catch(() => null);
      if (live && inside) setPlan(inside);
    })().catch((e) => {
      if (!live) return;
      setFault(text(e));
      onFiles({ path, version, paths: [], drawn: [], ends: 0, unread: 0 });
    });
    return () => void (live = false);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [near, path, version]);

  useEffect(() => {
    const s = sides.current;
    if (!s) return;
    let live = true;
    s.before.empty();
    s.after.empty();
    setNotes(NO_NOTES);
    setRefused(null);
    if (!plan) return;
    lead.current = "before";
    turned.current = false;
    void (async () => {
      const info = await s.before.open(plan, "before", () => null);
      if (!live || !info) return;
      s.before.scene.nearer(now.current.zoom);
      note(0, noteOf(info));
      setState({ path: plan.path, dealt: info.table.state !== "missing" });
      const ground = await s.before.ground().catch(() => "dark" as const);
      if (!live) return;
      [s.before, s.after].forEach((x) => x.scene.backdrop(ground));
      // Unless it was turned meanwhile.
      if (!turned.current) {
        s.before.face();
        s.before.scene.nearer(now.current.zoom);
      }
    })().catch((e) => live && setFault(text(e)));
    return () => void (live = false);
  }, [plan]);

  // Colours change faster than an effect opens: of those that wait only the newest counts.
  const want = useRef<{ plan: Plan; colors: Colors; keep: ReadonlySet<string> } | null>(null);
  const busy = useRef(false);
  const edited = changesNothing(recolor) && plan?.files.some((p) => edits.has(p)) ? edits : null;
  useEffect(() => {
    if (!plan) return void (want.current = null);
    const colors = colorsOf(recolor);
    want.current = { plan, colors: colors === "now" && !edited ? "before" : colors, keep };
    const work = async () => {
      if (busy.current) return;
      busy.current = true;
      while (want.current && sides.current) {
        const { plan, colors, keep } = want.current;
        want.current = null;
        const { before, after } = sides.current;
        const slow = setTimeout(() => setLate(true), LATE);
        await after.open(plan, colors, () => before.player, keep).then(
          (info) => {
            if (!info) return;
            setRefused(null);
            note(1, noteOf(info));
          },
          (e) => {
            if (colors !== "now") return setRefused(text(e));
            // A hidden one may not play at all.
            after.empty();
            note(1, { none: `It does not play as it is in the mod: ${text(e)}`, hard: null });
          },
        );
        clearTimeout(slow);
        setLate(false);
      }
      busy.current = false;
    };
    void work();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [plan, JSON.stringify(recolor), edited, [...keep].join()]);

  useEffect(() => {
    const s = sides.current;
    if (s?.before.player) setFault(null);
    s?.before.player?.seek(0);
    s?.after.player?.seek(0);
  }, [restart]);

  const zoomed = useRef(zoom);
  useEffect(() => {
    sides.current?.[lead.current].scene.nearer(zoom / zoomed.current);
    zoomed.current = zoom;
  }, [zoom]);

  const aim = () => {
    const s = sides.current;
    if (!s?.before.probe) return;
    lead.current = "before";
    s.before.face();
    s.before.scene.nearer(zoom);
  };
  const loading = near && !state && !fault;
  const lines = notes.map((n, i) => n && lineOf(n, empty[i] || !sides.current?.[i ? "after" : "before"].player));
  const after = late ? "Changing the colors…" : plan && afterLine(hiddenOf(plan.drawn, edits), !changesNothing(recolor), lines[1]);
  return (
    <div
      className="fx-wrap"
      ref={wrap}
      onDoubleClick={aim}
      // The wheel moves the page.
      onWheelCapture={(e) => ((turned.current = true), e.stopPropagation())}
    >
      <div className={"fx-side" + (compare ? "" : " off")} ref={hosts[0]} onPointerDownCapture={() => ((lead.current = "before"), (turned.current = true))}>
        {!fault && !refused && lines[0] && <span className="fx-msg">{lines[0]}</span>}
      </div>
      <div className="fx-side" ref={hosts[1]} onPointerDownCapture={() => ((lead.current = "after"), (turned.current = true))}>
        {state && !fault && !refused && after && !(compare && lines[0] === after) && <span className="fx-msg">{after}</span>}
      </div>
      {loading && <span className="fx-msg">Reading the effect and its textures…</span>}
      {(fault ?? refused) && <span className="fx-msg fx-bad">Cannot preview: {fault ?? refused}</span>}
      {stale && !fault && !refused && <span className="fx-msg fx-low">The view was turned, but this effect is too heavy to play again up to here. Its particles still go by the earlier view until it starts over.</span>}
      {!stale && state && !state.dealt && <span className="fx-msg fx-low">Plays with other random numbers: the game's were not found.</span>}
    </div>
  );
}
