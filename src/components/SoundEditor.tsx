import { useEffect, useMemo, useRef, useState } from "react";
import { Play, Save, SplitSquareHorizontal, Square, X } from "lucide-react";
import { useFocusBack } from "../lib/dialog";
import { bars, change, decode, peak, pieces, seconds, toWav, type Pcm } from "../lib/sound";
import "./sound-editor.css";

const W = 620;
const H = 132;
const sec = (s: number) => s.toFixed(2) + "s";

/**
 * Cutting a sound: drag over the wave to choose a piece, set how loud it is, listen, and use it. A long
 * recording can be cut into several sounds by keeping one piece after another.
 */
export default function SoundEditor({ title, load, use, useLabel, keep, onClose }: { title: string; load: () => Promise<ArrayBuffer>; /** Puts the piece where the sound came from. */ use?: (wav: ArrayBuffer) => Promise<void>; useLabel?: string; /** Keeps the piece among your sounds. */ keep: (wav: ArrayBuffer, name: string) => Promise<void>; onClose: () => void }) {
  const [pcm, setPcm] = useState<Pcm | null>(null);
  useFocusBack();
  const [err, setErr] = useState("");
  const [range, setRange] = useState<[number, number]>([0, 0]);
  const [gain, setGain] = useState(0);
  const [soft, setSoft] = useState(true);
  const [name, setName] = useState(title.replace(/\.[a-z0-9]+$/i, ""));
  const [busy, setBusy] = useState(false);
  const [done, setDone] = useState("");
  // Null until it is asked for; then the parts between the silences.
  const [quiet, setQuiet] = useState<number | null>(null);
  const [head, setHead] = useState<number | null>(null);
  const pic = useRef<HTMLCanvasElement>(null);
  const drag = useRef<{ from: number; edge: 0 | 1 | null } | null>(null);
  const sound = useRef<{ stop: () => void } | null>(null);

  useEffect(() => {
    let live = true;
    load()
      .then(decode)
      .then((p) => live && (setPcm(p), setRange([0, seconds(p)])))
      .catch((e) => live && setErr(`This sound could not be read: ${String(e)}`));
    return () => {
      live = false;
      sound.current?.stop();
    };
  }, []);

  const all = pcm ? seconds(pcm) : 0;
  const wave = useMemo(() => (pcm ? bars(pcm, Math.floor(W / 3)) : []), [pcm]);
  const top = useMemo(() => (pcm ? peak(pcm) : 0), [pcm]);
  const cuts = useMemo(() => (pcm && quiet != null ? pieces(pcm, quiet) : []), [pcm, quiet]);
  const [a, b] = range;
  const by = 10 ** (gain / 20);
  const x = (s: number) => (all ? (s / all) * W : 0);

  useEffect(() => {
    const c = pic.current?.getContext("2d");
    if (!c || !pcm) return;
    const css = getComputedStyle(document.documentElement);
    const lit = css.getPropertyValue("--lilac").trim() || "#c084fc";
    c.canvas.width = W * 2;
    c.canvas.height = H * 2;
    c.scale(2, 2);
    c.fillStyle = "rgba(255,255,255,.05)";
    c.fillRect(x(a), 0, x(b) - x(a), H);
    wave.forEach((v, i) => {
      const inside = i * 3 + 1 >= x(a) && i * 3 + 1 <= x(b);
      const loud = inside ? v * by : v;
      const h = Math.max(2, Math.min(1, loud) * (H - 16));
      c.fillStyle = !inside ? "rgba(255,255,255,.18)" : loud > 1 ? "#f87171" : lit;
      c.fillRect(i * 3, (H - h) / 2, 2, h);
    });
    c.fillStyle = "rgba(255,255,255,.35)";
    for (const [from, to] of cuts) c.fillRect(x(from), H - 4, x(to) - x(from) - 1, 4);
    c.fillStyle = "#fff";
    for (const s of [a, b]) {
      c.fillRect(Math.min(W - 2, Math.max(0, x(s) - 1)), 0, 2, H);
      c.beginPath();
      c.arc(Math.min(W - 5, Math.max(5, x(s))), H / 2, 5, 0, 7);
      c.fill();
    }
    if (head != null) c.fillRect(x(head), 0, 1, H);
  }, [pcm, wave, a, b, by, head, cuts]);

  const at = (e: React.PointerEvent) => {
    const r = e.currentTarget.getBoundingClientRect();
    return Math.max(0, Math.min(all, ((e.clientX - r.left) / r.width) * all));
  };
  const near = (s: number, t: number) => Math.abs(x(s) - x(t)) < 9;
  const down = (e: React.PointerEvent) => {
    const s = at(e);
    e.currentTarget.setPointerCapture(e.pointerId);
    drag.current = { from: s, edge: near(s, a) ? 0 : near(s, b) ? 1 : null };
  };
  const move = (e: React.PointerEvent) => {
    const d = drag.current;
    if (!d) return;
    const s = at(e);
    if (d.edge === 0) setRange([Math.min(s, b - 0.02), b]);
    else if (d.edge === 1) setRange([a, Math.max(s, a + 0.02)]);
    else if (Math.abs(x(s) - x(d.from)) > 4) setRange([Math.min(s, d.from), Math.max(s, d.from)]);
  };

  const piece = () => change(pcm!, { from: a, to: b, gain, soft });
  /** Each part between the silences becomes a sound of its own. */
  const keepAll = async () => {
    for (const [i, [from, to]] of cuts.entries()) await keep(toWav(change(pcm!, { from, to, gain, soft })), `${name.trim()} ${String(i + 1).padStart(2, "0")}`);
  };
  function listen() {
    if (sound.current) return sound.current.stop();
    if (!pcm) return;
    const el = new Audio(URL.createObjectURL(new Blob([toWav(piece())], { type: "audio/wav" })));
    let [frame, over] = [0, false];
    const tell = () => {
      // Stopped before the first sound came.
      if (over) return;
      setHead(a + el.currentTime);
      frame = requestAnimationFrame(tell);
    };
    const stop = () => {
      over = true;
      cancelAnimationFrame(frame);
      el.pause();
      URL.revokeObjectURL(el.src);
      sound.current = null;
      setHead(null);
    };
    el.onended = stop;
    sound.current = { stop };
    void el.play().then(tell, (e) => over || (stop(), setErr(String(e))));
  }
  async function run(f: () => Promise<void>, said: string) {
    setBusy(true);
    setErr("");
    setDone("");
    try {
      await f();
      setDone(said);
    } catch (e) {
      setErr(String(e));
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="ask-dim" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div
        className="ask-card snde"
        role="dialog"
        aria-label={"Edit " + title}
        tabIndex={-1}
        ref={(el) => {
          if (el && !el.contains(document.activeElement)) el.focus();
        }}
        onKeyDown={(e) => {
          if (e.key === "Escape") onClose();
          if (e.key === " " && !/^(INPUT|BUTTON)$/.test((e.target as HTMLElement).tagName)) (e.preventDefault(), listen());
          e.stopPropagation();
        }}
      >
        <header>
          <h3>{title}</h3>
          <button className="icon-btn" onClick={onClose} aria-label="Close" title="Close (Esc)"><X size={16} /></button>
        </header>
        <div className="snde-wave">
          {pcm ? <canvas ref={pic} style={{ aspectRatio: `${W} / ${H}` }} onPointerDown={down} onPointerMove={move} onPointerUp={() => (drag.current = null)} onDoubleClick={() => setRange([0, all])} title="Drag to choose a piece. Double-click takes it all." /> : <p className="muted">{err || "Reading the sound…"}</p>}
        </div>
        <div className="snde-row">
          <button onClick={listen} disabled={!pcm}>{head == null ? <Play size={15} /> : <Square size={13} />} {head == null ? "Listen" : "Stop"}</button>
          <span className="muted small">{sec(a)} to {sec(b)}, {sec(b - a)} of {sec(all)}</span>
          <label className="snde-gain">Volume
            <input type="range" min={-18} max={18} step={0.5} value={gain} onChange={(e) => setGain(+e.target.value)} onDoubleClick={() => setGain(0)} />
            <span>{gain > 0 ? "+" : ""}{gain} dB</span>
          </label>
          <button className="small-btn" disabled={!top} title="As loud as it can be without distortion" onClick={() => setGain(Math.max(-18, Math.min(18, Math.floor(-20 * Math.log10(top) * 2) / 2)))}>Fit</button>
        </div>
        <label className="pop-check"><input type="checkbox" checked={soft} onChange={(e) => setSoft(e.target.checked)} /> Soft start and end, so a cut does not click</label>
        {quiet == null ? (
          <button className="ghost snde-split" disabled={!pcm} onClick={() => setQuiet(-40)}><SplitSquareHorizontal size={15} /> Split a long recording at its silences</button>
        ) : (
          <div className="snde-row">
            <span>{cuts.length ? `${cuts.length} piece${cuts.length === 1 ? "" : "s"} found` : "No pieces found"}</span>
            <label className="snde-gain">Find more
              <input type="range" min={-60} max={-15} step={1} value={quiet} onChange={(e) => setQuiet(+e.target.value)} title="What counts as silence" />
            </label>
            <button disabled={!cuts.length || busy || !name.trim()} onClick={() => run(keepAll, `${cuts.length} sounds kept, "${name.trim()} 01" and on.`)}><Save size={15} /> Keep all {cuts.length || ""}</button>
          </div>
        )}
        {top * by > 1 && <p className="snde-note">The red parts are too loud and will sound distorted.</p>}
        {err && pcm && <p className="snde-note bad">{err}</p>}
        {done && !err && <p className="snde-note ok">{done}</p>}
        <footer>
          <input aria-label="Name for your sounds" value={name} onChange={(e) => setName(e.target.value)} />
          <button disabled={!pcm || busy || !name.trim()} onClick={() => run(() => keep(toWav(piece()), name.trim()), `"${name.trim()}" is in your sounds. Choose another piece to keep more.`)}><Save size={15} /> Keep in your sounds</button>
          {use && <button className="primary" disabled={!pcm || busy} onClick={() => run(async () => (await use(toWav(piece())), onClose()), "")}>{useLabel ?? "Use it"}</button>}
        </footer>
      </div>
    </div>
  );
}
