import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Box, ChevronRight, Info, Loader2, Pause, Play, Repeat, SkipBack, SkipForward, SquareStack, TriangleAlert, X } from "lucide-react";
import { call } from "../lib/call";
import { useFocusBack } from "../lib/dialog";
import { listen } from "../lib/listen";
import ModelViewer, { type PlayState, type ViewerHandle } from "../components/ModelViewer";
import FindBox from "../components/FindBox";
import Popover from "../components/Popover";
import { clearTextureCache, fetchClip, loadTexture } from "../lib/backend";
import { useDeadlockShader } from "../components/ShaderToggle";
import { byGame, overTime, setting, slotName, switchedOff, type Line } from "./features";
import type { ClipInfo, MaterialInfo, SessionSummary, TexturePreview } from "../types";
import { grouped } from "../lib/numbers";
import "./viewer.css";

const SPEEDS = [0.1, 0.25, 0.5, 1, 1.5, 2];

const fmt = (t: number) => t.toFixed(2) + " s";
const fileName = (p: string) => p.split("/").pop() ?? p;
const folderOf = (p: string) => p.slice(0, Math.max(0, p.lastIndexOf("/")));

export default function ViewerWindow() {
  const [path, setPath] = useState<string | null>(null);
  const [summary, setSummary] = useState<SessionSummary | null>(null);
  const [glb, setGlb] = useState<ArrayBuffer | null>(null);
  const [error, setError] = useState("");
  // Bumped to load the same model again (asked again, or its textures were edited).
  const [reload, setReload] = useState(0);

  // Which model to show: ask once at start, then follow "viewer-open" events.
  useEffect(() => {
    let live = true;
    call("viewer_target").then((p) => live && p && setPath(p));
    const un = listen<string>("viewer-open", (e) => {
      setPath(e.payload);
      setReload((n) => n + 1);
    });
    const un2 = listen("textures-changed", () => setReload((n) => n + 1));
    return () => {
      live = false;
      un.then((f) => f());
      un2.then((f) => f());
    };
  }, []);

  useEffect(() => {
    if (!path) return;
    let live = true;
    setError("");
    setSummary(null);
    setGlb(null);
    clearTextureCache();
    (async () => {
      try {
        const s = (await call("model_open", { path })) as SessionSummary;
        if (!live) return;
        setSummary(s);
        const buf = await call("model_glb");
        if (live) setGlb(buf);
      } catch (e) {
        if (live) setError(String(e));
      }
    })();
    return () => {
      live = false;
    };
  }, [path, reload]);

  if (path && summary && glb) return <Loaded key={path} path={path} summary={summary} glb={glb} />;
  return (
    <div className="vw empty-page">
      <div className="empty-card" role={error ? "alert" : "status"}>
        {error ? <TriangleAlert size={34} strokeWidth={1.4} /> : path ? <Loader2 size={30} className="spin" /> : <Box size={34} strokeWidth={1.4} />}
        <h2>{error ? "This model does not open" : path ? "Building " + fileName(path) : "No model open"}</h2>
        <p>{error || (path ? "The first time takes a few seconds." : "Pick a model in the VPK Browser and press Open viewer.")}</p>
        {error && <button onClick={() => setReload((n) => n + 1)}>Try again</button>}
      </div>
    </div>
  );
}

function Loaded({ path, summary, glb }: { path: string; summary: SessionSummary; glb: ArrayBuffer }) {
  const viewer = useRef<ViewerHandle>(null);
  const [tab, setTab] = useState<"anims" | "mats">("anims");
  const [filter, setFilter] = useState("");
  const [clips, setClips] = useState<ClipInfo[]>(summary.clips);
  const [current, setCurrent] = useState<number | null>(null);
  const [clipError, setClipError] = useState("");
  const [ps, setPs] = useState<PlayState>({ time: 0, duration: 0, playing: false });
  const [speed, setSpeed] = useState(1);
  const [loop, setLoop] = useState(true);
  const [autoNext, setAutoNext] = useState(false);
  const reqId = useRef(0);
  // What the creator chose; the opening clip may hold its last frame instead.
  const wanted = useRef(true);

  const q = filter.trim().toLowerCase();
  const visible = useMemo(() => (q ? clips.filter((c) => c.name.toLowerCase().includes(q)) : clips), [clips, q]);
  const mats = useMemo(() => (q ? summary.materials.filter((m) => m.path.toLowerCase().includes(q)) : summary.materials), [summary, q]);

  const play = useCallback(async (index: number, opening?: { looping: boolean }) => {
    const id = ++reqId.current;
    setClipError("");
    setCurrent(index);
    try {
      const { info, glb } = await fetchClip(index);
      if (id !== reqId.current) return; // user already clicked another clip
      setClips((cs) => cs.map((c) => (c.index === index ? info : c)));
      const loop = opening?.looping ?? wanted.current;
      setLoop(loop);
      await viewer.current?.playClip(glb, { loop, frame: !!opening });
    } catch (e) {
      if (id === reqId.current) setClipError(`${clips[index]?.name ?? index} does not play: ${String(e)}`);
    }
  }, [clips]);

  const step = useCallback(
    (dir: 1 | -1) => {
      if (!visible.length) return;
      const pos = visible.findIndex((c) => c.index === current);
      // Not in the list that is shown: from its start, or its end.
      const next = visible[pos < 0 ? (dir > 0 ? 0 : visible.length - 1) : (pos + dir + visible.length) % visible.length];
      play(next.index);
    },
    [visible, current, play],
  );

  // The Animations page asked for a clip: play it by name (now, and on each later ask).
  const clipsRef = useRef(clips);
  clipsRef.current = clips;
  const playRef = useRef(play);
  playRef.current = play;
  useEffect(() => {
    let first = true;
    const take = async () => {
      const name = await call("viewer_take_clip");
      const o = summary.opening;
      if (!name && first && o?.index != null) playRef.current(o.index, o);
      first = false;
      if (!name) return;
      const c = clipsRef.current.find((x) => x.name === name);
      if (c) {
        setTab("anims");
        setFilter("");
        playRef.current(c.index);
      } else setClipError(`This model has no animation named ${name}`);
    };
    take();
    const un = listen("viewer-play", take);
    return () => {
      un.then((f) => f());
    };
  }, []);

  // A one-shot clip ended: move on if asked to.
  const onFinished = useCallback(() => {
    if (autoNext) step(1);
  }, [autoNext, step]);

  const cur = clips.find((c) => c.index === current) ?? null;
  // The list holds hundreds of clips: keep the played one in sight.
  const row = useRef<HTMLButtonElement>(null);
  // It gives a promise back, which is no clean-up.
  useEffect(() => void row.current?.scrollIntoView({ block: "nearest" }), [current, tab]);

  const toggle = () => (ps.duration ? viewer.current?.setPlaying(!ps.playing) : cur ? play(cur.index) : step(1));
  const rest = () => {
    reqId.current++;
    setCurrent(null);
    setClipError("");
    viewer.current?.bindPose();
  };
  const again = (on: boolean) => {
    wanted.current = on;
    setLoop(on);
    viewer.current?.setLoop(on);
  };

  // Space plays and pauses, the arrows go through the list, unless something being typed in or pressed needs them.
  const keys = useRef({ toggle, step });
  keys.current = { toggle, step };
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      const t = e.target as HTMLElement;
      if (e.ctrlKey || e.metaKey || e.altKey || t.closest("input, select, textarea, [role=dialog]")) return;
      if (e.key === " " && !t.closest("button:not(.vw-clip)")) keys.current.toggle();
      else if (e.key === "ArrowDown") keys.current.step(1);
      else if (e.key === "ArrowUp") keys.current.step(-1);
      else return;
      e.preventDefault();
    };
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  }, []);

  const st = summary.stats;
  return (
    <div className="vw">
      <aside className="vw-side">
        <header className="vw-head">
          <h1 title={path}>{fileName(path)}</h1>
          <p title={path}>{folderOf(path)}</p>
        </header>
        <div className="seg vw-tabs" role="tablist">
          <button role="tab" aria-selected={tab === "anims"} className={tab === "anims" ? "on" : ""} onClick={() => setTab("anims")}>
            Animations <small>{grouped(clips.length)}</small>
          </button>
          <button role="tab" aria-selected={tab === "mats"} className={tab === "mats" ? "on" : ""} onClick={() => setTab("mats")}>
            Materials <small>{grouped(summary.materials.length)}</small>
          </button>
        </div>
        <FindBox value={filter} onChange={setFilter} label={tab === "anims" ? "Search animations" : "Search materials"} placeholder="Search" shortcut />
        {tab === "anims" ? (
          <div className="vw-list">
            {visible.map((c) => (
              <button
                key={c.index}
                ref={c.index === current ? row : undefined}
                className={"vw-clip" + (c.index === current ? " sel" : "")}
                aria-current={c.index === current || undefined}
                onClick={() => play(c.index)}
                title={c.name + (c.kind === "loose" ? "\nFrom a file of its own, not from inside the model" : "") + (c.additive ? "\nPlays over another animation in the game" : "")}
              >
                <span className="vw-name">{c.name}</span>
                {c.additive && <SquareStack size={13} aria-label="Plays over another animation" />}
                {c.duration != null && <span className="vw-num">{fmt(c.duration)}</span>}
              </button>
            ))}
            {!visible.length && <p className="vw-none">{clips.length ? "Nothing has that name." : "No animations were found for this model."}</p>}
          </div>
        ) : (
          <div className="vw-list">
            {mats.map((m) => (
              <Material key={m.path} m={m} />
            ))}
            {!mats.length && <p className="vw-none">{q ? "Nothing has that name." : "This model has no materials."}</p>}
          </div>
        )}
      </aside>

      <section className="vw-main">
        <ModelViewer
          ref={viewer}
          glb={glb}
          constraints={summary.constraints}
          onPlayState={setPs}
          onFinished={onFinished}
          bar={
            <Popover bare className="icon-btn" title="About this model" label={<Info size={16} aria-label="About this model" />} panel="vw-about">
              <dl>
                <dt>Triangles</dt>
                <dd>{grouped(st.triangles)}</dd>
                <dt>Bones</dt>
                <dd>{grouped(st.bones)}</dd>
                <dt>Materials</dt>
                <dd>{grouped(st.materials)}</dd>
                <dt>Animations</dt>
                <dd>{grouped(st.clips)}</dd>
              </dl>
              <p>Drag to turn, scroll to zoom, drag with the right button to move. Space plays and pauses; Up and Down go through the animations.</p>
            </Popover>
          }
        />
        <div className="vw-dock">
          {clipError ? (
            <p className="vw-say bad" role="alert">
              {clipError}
            </p>
          ) : (
            cur?.additive && <p className="vw-say">In the game this plays over another animation. Here it plays over the rest pose.</p>
          )}
          {clips.length > 0 && (
            <div className="vw-play">
              <button className="icon-btn" onClick={() => step(-1)} disabled={!visible.length} title="Previous animation (Up)" aria-label="Previous animation">
                <SkipBack size={16} />
              </button>
              <button className="icon-btn go" onClick={toggle} title={ps.playing ? "Pause (Space)" : "Play (Space)"} aria-label={ps.playing ? "Pause" : "Play"}>
                {ps.playing ? <Pause size={17} /> : <Play size={17} />}
              </button>
              <button className="icon-btn" onClick={() => step(1)} disabled={!visible.length} title="Next animation (Down)" aria-label="Next animation">
                <SkipForward size={16} />
              </button>
              <input
                type="range"
                aria-label="Place in the animation"
                min={0}
                max={ps.duration || 1}
                step={0.001}
                value={Math.min(ps.time, ps.duration || 1)}
                disabled={!ps.duration}
                onChange={(e) => viewer.current?.seek(parseFloat(e.target.value))}
              />
              <span className="vw-time">
                {ps.time.toFixed(2)} / {fmt(ps.duration)}
              </span>
              <button className="icon-btn" aria-pressed={loop} aria-label="Repeat" title="Repeat this animation" onClick={() => again(!loop)}>
                <Repeat size={16} />
              </button>
              <Popover bare className="vw-speed" title="Speed and more" label={`${speed}×`} panel="vw-more">
                {(close) => (
                  <>
                    <div className="pop-h">Speed</div>
                    <div className="seg">
                      {SPEEDS.map((x) => (
                        <button key={x} className={x === speed ? "on" : ""} aria-pressed={x === speed} onClick={() => (setSpeed(x), viewer.current?.setSpeed(x))}>
                          {x}×
                        </button>
                      ))}
                    </div>
                    <label>
                      <input type="checkbox" checked={autoNext} onChange={(e) => (setAutoNext(e.target.checked), e.target.checked && again(false))} /> Go on to the next one when it ends
                    </label>
                    <button onClick={() => (rest(), close())}>Show the rest pose</button>
                  </>
                )}
              </Popover>
            </div>
          )}
        </div>
      </section>
    </div>
  );
}

const Said = ({ line, bad }: { line: Line; bad?: boolean }) => (
  <li className={bad ? "bad" : undefined} title={"In the game's files: " + line.raw}>
    {line.text}
  </li>
);

function Material({ m }: { m: MaterialInfo }) {
  const lit = useDeadlockShader();
  const [open, setOpen] = useState(false);
  const [big, setBig] = useState<{ title: string; file: string } | null>(null);
  const on = m.features.filter((f) => !m.off?.[f]);
  const left = [...byGame(m.by_game), ...overTime(m.over_time)];
  return (
    <div className="vw-mat">
      <button className="vw-clip" aria-expanded={open} onClick={() => setOpen(!open)} title={m.path}>
        <ChevronRight size={14} className={"chev" + (open ? " open" : "")} />
        <span className="vw-name">{fileName(m.path)}</span>
        {!m.found && <span className="tag warn">missing</span>}
        <span className="vw-num">{m.textures.length}</span>
      </button>
      {open && (
        <div className="vw-matbody">
          <div className="vw-tex">
            {m.textures.map((t) => (
              <div key={t.slot + t.path}>
                {t.found ? <Thumb file={t.file} onClick={() => setBig({ title: `${slotName(t.slot)}, ${fileName(t.path)}`, file: t.file })} /> : <div className="vw-thumb none">missing</div>}
                <span title={`${slotName(t.slot)} (${t.slot})\n${t.path}`}>{slotName(t.slot)}</span>
              </div>
            ))}
          </div>
          {m.features.length > 0 && (
            <ul>
              {m.features.map((f) => {
                const off = m.off?.[f];
                const line = off ? switchedOff(f, off) : setting(m.shader, f, { on, slots: m.textures.map((t) => t.slot), values: m.by_game, lit });
                return <Said key={f} line={line} bad={!!off} />;
              })}
            </ul>
          )}
          {left.length > 0 && (
            <>
              <h3>Changes in the game</h3>
              <ul>
                {left.map((line) => (
                  <Said key={line.raw} line={line} />
                ))}
              </ul>
            </>
          )}
          <p>Shader: {m.shader || "unknown"}</p>
        </div>
      )}
      {big && <Lightbox title={big.title} file={big.file} onClose={() => setBig(null)} />}
    </div>
  );
}

function useTexture(file: string, maxDim: number) {
  const [data, setData] = useState<TexturePreview | null>(null);
  const [err, setErr] = useState("");
  useEffect(() => {
    let live = true;
    setData(null);
    setErr("");
    loadTexture(file, maxDim)
      .then((d) => live && setData(d))
      .catch((e) => live && setErr(String(e)));
    return () => {
      live = false;
    };
  }, [file, maxDim]);
  return { data, err };
}

function Thumb({ file, onClick }: { file: string; onClick: () => void }) {
  const { data, err } = useTexture(file, 256);
  if (err)
    return (
      <div className="vw-thumb none" title={err}>
        does not open
      </div>
    );
  if (!data) return <div className="vw-thumb none" />;
  return (
    <button className="vw-thumb checker" onClick={onClick} title={`${data.source_width}×${data.source_height}`}>
      <img src={data.data_url} alt={fileName(file)} />
    </button>
  );
}

function Lightbox({ title, file, onClose }: { title: string; file: string; onClose: () => void }) {
  useFocusBack();
  const { data, err } = useTexture(file, 2048);
  useEffect(() => {
    const k = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", k);
    return () => window.removeEventListener("keydown", k);
  }, [onClose]);
  return (
    <div className="vw-big" role="dialog" aria-modal aria-label={title} onClick={onClose}>
      <div onClick={(e) => e.stopPropagation()}>
        <header>
          <span>
            {title}
            {data && ` · ${data.source_width}×${data.source_height}`}
          </span>
          <button autoFocus className="icon-btn" title="Close (Esc)" aria-label="Close" onClick={onClose}>
            <X size={16} />
          </button>
        </header>
        {err && <p className="vfx-err small">{err}</p>}
        {!data && !err && <Loader2 size={22} className="spin" />}
        {data && (
          <div className="checker">
            <img src={data.data_url} alt={title} />
          </div>
        )}
      </div>
    </div>
  );
}
