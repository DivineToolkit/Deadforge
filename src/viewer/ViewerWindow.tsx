import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { ChevronRight, Pause, Play, SkipBack, SkipForward } from "lucide-react";
import { call } from "../lib/call";
import { listen } from "@tauri-apps/api/event";
import ModelViewer, { type PlayState, type ViewerHandle } from "../components/ModelViewer";
import { clearTextureCache, fetchClip, loadTexture } from "../lib/backend";
import { useDeadlockShader } from "../components/ShaderToggle";
import { byGame, overTime, setting, slotName, switchedOff, type Line } from "./features";
import type { ClipInfo, MaterialInfo, SessionSummary, TexturePreview } from "../types";
import { grouped } from "../lib/numbers";

const SPEEDS = [0.1, 0.25, 0.5, 1, 1.5, 2];

function fmt(t: number) {
  return t.toFixed(2) + "s";
}

const s = (n: number) => (n === 1 ? "" : "s");

function fileName(p: string) {
  return p.split("/").pop() ?? p;
}

export default function ViewerWindow() {
  const [path, setPath] = useState<string | null>(null);
  const [summary, setSummary] = useState<SessionSummary | null>(null);
  const [glb, setGlb] = useState<ArrayBuffer | null>(null);
  const [error, setError] = useState("");
  const [loading, setLoading] = useState(false);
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
    setLoading(true);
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
      } finally {
        if (live) setLoading(false);
      }
    })();
    return () => {
      live = false;
    };
  }, [path, reload]);

  return (
    <div className="vw">
      <header className="vw-head">
        <strong>{path ? fileName(path) : "No model"}</strong>
        <span className="muted small vw-path">{path}</span>
        {summary && (
          <span className="muted small vw-stats">
            {grouped(summary.stats.triangles)} triangle{s(summary.stats.triangles)} · {summary.stats.bones} bone{s(summary.stats.bones)} ·{" "}
            {summary.stats.materials} material{s(summary.stats.materials)} · {summary.stats.clips} clip{s(summary.stats.clips)}
          </span>
        )}
      </header>
      {!path && <p className="muted vw-msg">Pick a .vmdl_c in the VPK Browser and press “Open in viewer window”.</p>}
      {loading && <p className="muted vw-msg">Building model (first one can take a few seconds)…</p>}
      {error && <p className="vfx-err vw-msg">Could not open model: {error}</p>}
      {summary && glb && <Loaded key={path} summary={summary} glb={glb} />}
    </div>
  );
}

function Loaded({ summary, glb }: { summary: SessionSummary; glb: ArrayBuffer }) {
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

  const visible = useMemo(() => {
    const q = filter.trim().toLowerCase();
    return q ? clips.filter((c) => c.name.toLowerCase().includes(q)) : clips;
  }, [clips, filter]);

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
      if (id === reqId.current) setClipError(`${clips[index]?.name ?? index}: ${String(e)}`);
    }
  }, [clips]);

  const step = useCallback(
    (dir: 1 | -1) => {
      if (!visible.length) return;
      const pos = visible.findIndex((c) => c.index === current);
      const next = visible[(pos + dir + visible.length) % visible.length];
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
      } else setClipError(`${name}: this model has no clip with that name`);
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

  return (
    <div className="vw-body">
      <aside className="vw-side">
        <div className="vw-tabs">
          <button className={tab === "anims" ? "on" : ""} onClick={() => setTab("anims")}>
            Animations ({clips.length})
          </button>
          <button className={tab === "mats" ? "on" : ""} onClick={() => setTab("mats")}>
            Materials ({summary.materials.length})
          </button>
        </div>

        {tab === "anims" ? (
          <>
            <input
              className="vw-filter"
              placeholder="Filter animations…"
              value={filter}
              onChange={(e) => setFilter(e.target.value)}
            />
            <div className="vw-list">
              {visible.map((c) => (
                <button
                  key={c.index}
                  ref={c.index === current ? row : undefined}
                  className={"vw-clip" + (c.index === current ? " sel" : "")}
                  onClick={() => play(c.index)}
                  title={c.name}
                >
                  <span className="vw-clipname">{c.name}</span>
                  {c.kind === "loose" && <span className="tag">file</span>}
                  {c.additive && <span className="tag warn">additive</span>}
                  {c.duration != null && <span className="muted small">{fmt(c.duration)}</span>}
                </button>
              ))}
              {!visible.length && (
                <p className="muted small vw-pad">
                  {clips.length ? "No animation matches." : "This model has no animations we can find."}
                </p>
              )}
            </div>
            <p className="muted small vw-pad">
              Shows the clips inside the model, in its own <code>clips/</code> folder, and made for its skeleton elsewhere.
            </p>
          </>
        ) : (
          <div className="vw-list">
            {summary.materials.map((m) => (
              <Material key={m.path} m={m} />
            ))}
            {!summary.materials.length && <p className="muted small vw-pad">No materials.</p>}
          </div>
        )}
      </aside>

      <section className="vw-main">
        <ModelViewer ref={viewer} glb={glb} constraints={summary.constraints} onPlayState={setPs} onFinished={onFinished} />
        {clipError && <p className="vfx-err small vw-pad">Cannot play {clipError}</p>}
        {cur?.additive && (
          <p className="muted small vw-pad">
            This additive clip plays over the rest pose. In game, the base animation can vary.
          </p>
        )}
        <div className="vw-transport">
          <button onClick={() => step(-1)} disabled={!visible.length} title="Previous"><SkipBack size={15} /></button>
          <button
            onClick={() => (ps.duration ? viewer.current?.setPlaying(!ps.playing) : cur && play(cur.index))}
            disabled={current == null}
            title="Play / pause"
            className="primary"
          >
            {ps.playing ? <Pause size={15} /> : <Play size={15} />}
          </button>
          <button onClick={() => step(1)} disabled={!visible.length} title="Next"><SkipForward size={15} /></button>
          <input
            className="vw-scrub"
            type="range"
            min={0}
            max={ps.duration || 1}
            step={0.001}
            value={Math.min(ps.time, ps.duration || 1)}
            disabled={!ps.duration}
            onChange={(e) => viewer.current?.seek(parseFloat(e.target.value))}
          />
          <span className="small vw-time">
            {fmt(ps.time)} / {fmt(ps.duration)}
          </span>
          <select
            value={speed}
            onChange={(e) => {
              const x = parseFloat(e.target.value);
              setSpeed(x);
              viewer.current?.setSpeed(x);
            }}
          >
            {SPEEDS.map((s) => (
              <option key={s} value={s}>
                {s}×
              </option>
            ))}
          </select>
          <label className="small">
            <input
              type="checkbox"
              checked={loop}
              onChange={(e) => {
                wanted.current = e.target.checked;
                setLoop(e.target.checked);
                viewer.current?.setLoop(e.target.checked);
              }}
            />{" "}
            loop
          </label>
          <label className="small" title="When a clip ends, play the next one (turn loop off)">
            <input type="checkbox" checked={autoNext} onChange={(e) => setAutoNext(e.target.checked)} /> auto-next
          </label>
          <button
            className="bind"
            onClick={() => {
              reqId.current++;
              setCurrent(null);
              viewer.current?.bindPose();
            }}
          >
            Rest pose
          </button>
        </div>
      </section>
    </div>
  );
}

function Said({ line, bad }: { line: Line; bad?: boolean }) {
  return (
    <div className={"vw-line small" + (bad ? " bad" : "")}>
      {line.text} <code title="The name in the game's files">{line.raw}</code>
    </div>
  );
}

function Material({ m }: { m: MaterialInfo }) {
  const lit = useDeadlockShader();
  const [open, setOpen] = useState(false);
  const [big, setBig] = useState<{ title: string; file: string } | null>(null);
  const on = m.features.filter((f) => !m.off?.[f]);
  const left = [...byGame(m.by_game), ...overTime(m.over_time)];
  return (
    <div className={"vw-mat" + (m.found ? "" : " missing")}>
      <button className="vw-mathead" onClick={() => setOpen(!open)}>
        <ChevronRight size={13} className={"chev" + (open ? " open" : "")} />
        <span className="vw-clipname" title={m.path}>{fileName(m.path)}</span>
        {!m.found && <span className="tag warn">missing</span>}
        {left.length > 0 && <span className="tag" title={left.map((l) => l.text).join("\n")}>{left.length} vary in game</span>}
        <span className="muted small">{m.textures.length} tex</span>
      </button>
      {open && (
        <div className="vw-matbody">
          <div className="small">
            shader: <code>{m.shader || "unknown"}</code>
          </div>
          {m.features.length > 0 && (
            <div className="vw-lines">
              {m.features.map((f) => {
                const off = m.off?.[f];
                const line = off ? switchedOff(f, off) : setting(m.shader, f, { on, slots: m.textures.map((t) => t.slot), values: m.by_game, lit });
                return <Said key={f} line={line} bad={!!off} />;
              })}
            </div>
          )}
          {left.length > 0 && <div className="vw-lines">{left.map((line) => <Said key={line.raw} line={line} />)}</div>}
          <div className="vw-texgrid">
            {m.textures.map((t) => (
              <div key={t.slot + t.path} className="vw-tex">
                {t.found ? (
                  <Thumb file={t.file} onClick={() => setBig({ title: `${slotName(t.slot)} (${t.slot}) - ${fileName(t.path)}`, file: t.file })} />
                ) : (
                  <div className="vw-thumb none small muted">missing</div>
                )}
                <div className="small vw-slot" title={`${slotName(t.slot)}\n${t.path}`}>{slotName(t.slot)}</div>
                <code className="vw-raw" title={t.slot}>{t.slot}</code>
              </div>
            ))}
          </div>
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
      <div className="vw-thumb none vw-err" title={err} onClick={() => navigator.clipboard?.writeText(err).catch(() => {})}>
        failed: {err}
      </div>
    );
  if (!data) return <div className="vw-thumb none small muted">…</div>;
  return (
    <button className="vw-thumb checker" onClick={onClick} title={`${data.source_width}×${data.source_height}`}>
      <img src={data.data_url} alt={file} />
    </button>
  );
}

function Lightbox({ title, file, onClose }: { title: string; file: string; onClose: () => void }) {
  const { data, err } = useTexture(file, 2048);
  useEffect(() => {
    const k = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", k);
    return () => window.removeEventListener("keydown", k);
  }, [onClose]);
  return (
    <div className="vw-lightbox" onClick={onClose}>
      <div className="vw-lbbox" onClick={(e) => e.stopPropagation()}>
        <div className="small">
          {title}
          {data && ` · ${data.source_width}×${data.source_height}`}
          <button className="vw-close" onClick={onClose}>Close</button>
        </div>
        {err && <p className="vfx-err small">{err}</p>}
        {!data && !err && <p className="muted small">Decoding…</p>}
        {data && (
          <div className="checker vw-lbimg">
            <img src={data.data_url} alt={title} />
          </div>
        )}
      </div>
    </div>
  );
}
