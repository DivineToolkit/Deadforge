// Fitting a picture into its place in the game: drag it, zoom it, see at once what the game will show.
import { useEffect, useMemo, useRef, useState } from "react";
import { X } from "lucide-react";
import { useFocusBack } from "../lib/dialog";
import { useFraming, type Framed, type Place } from "../lib/framePicture";
import { FILL, growth, hasGaps, moved, MOST, partOf, wholeZoom, zoomed, type Framing } from "../lib/framing";
import "./frame-dialog.css";

const hex = (c: readonly number[]) => "#" + c.map((v) => v.toString(16).padStart(2, "0")).join("");
const rgb = (h: string) => [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16)) as [number, number, number];

function useImage(url: string): HTMLImageElement | null {
  const [img, setImg] = useState<HTMLImageElement | null>(null);
  useEffect(() => {
    let live = true;
    const i = new Image();
    i.onload = () => live && setImg(i);
    i.src = url;
    return () => void (live = false);
  }, [url]);
  return img;
}

/** The mean color along the edges of a picture, to put behind it. */
function edgeColor(img: HTMLImageElement): [number, number, number] {
  const c = document.createElement("canvas");
  c.width = c.height = 16;
  const g = c.getContext("2d", { willReadFrequently: true })!;
  g.drawImage(img, 0, 0, 16, 16);
  const d = g.getImageData(0, 0, 16, 16).data;
  const sum = [0, 0, 0];
  let n = 0;
  for (let i = 0; i < 256; i++) {
    const [x, y] = [i % 16, i >> 4];
    if (x > 0 && x < 15 && y > 0 && y < 15) continue;
    for (let k = 0; k < 3; k++) sum[k] += d[i * 4 + k];
    n++;
  }
  return sum.map((v) => Math.round(v / n)) as [number, number, number];
}

type Look = { framing: Framing; fill: [number, number, number] | null; keepShape: boolean };

/** What the game will show, drawn in a canvas of `w` × `h` points. */
function Result({ img, place, look, w, h, className, label }: { img: HTMLImageElement | null; place: Place; look: Look; w: number; h: number; className?: string; label?: string }) {
  const ref = useRef<HTMLCanvasElement>(null);
  const old = useImage(place.old);
  useEffect(() => {
    const c = ref.current;
    if (!c || !img) return;
    const dpr = Math.min(2, window.devicePixelRatio || 1);
    c.width = Math.max(1, Math.round(w * dpr));
    c.height = Math.max(1, Math.round(h * dpr));
    const g = c.getContext("2d")!;
    g.imageSmoothingQuality = "high";
    const pic = { width: img.naturalWidth, height: img.naturalHeight };
    const p = partOf(pic, place, look.framing);
    if (look.fill && hasGaps(pic, place, look.framing)) {
      g.fillStyle = hex(look.fill);
      g.fillRect(0, 0, c.width, c.height);
    }
    const [sx, sy] = [c.width / p.width, c.height / p.height];
    g.drawImage(img, -p.x * sx, -p.y * sy, pic.width * sx, pic.height * sy);
    if (look.keepShape && old) {
      g.globalCompositeOperation = "destination-in";
      g.drawImage(old, 0, 0, c.width, c.height);
    }
  }, [img, old, place, look, w, h]);
  return <canvas ref={ref} className={className} style={{ width: w, height: h }} role="img" aria-label={label} />;
}

export default function FrameDialog() {
  const q = useFraming();
  return q ? <Open key={q.given.url} q={q} /> : null;
}

const STAGE = { width: 540, height: 400 };

function Open({ q }: { q: Framed }) {
  const { given, places } = q;
  const img = useImage(given.url);
  const [at, setAt] = useState(0);
  const place = places[at];
  const [framing, setFraming] = useState<Framing>(FILL);
  const [fill, setFill] = useState<[number, number, number] | null>(null);
  const solid = places.every((p) => p.cutout < 0.005);
  const [sharpen, setSharpen] = useState(true);
  const canCut = given.opaque && places.some((p) => p.cutout >= 0.005);
  // Cut corners are kept; the outline of an old figure is not what a new picture wants.
  const [keepShape, setKeepShape] = useState(canCut && places.every((p) => p.cutout < 0.35));
  const box = useRef<HTMLDivElement>(null);
  const card = useRef<HTMLDivElement>(null);
  useFocusBack();
  useEffect(() => {
    // Nothing see-through is behind a full picture of the game, so what is left over gets a color.
    if (img && solid) setFill(edgeColor(img));
  }, [img, solid]);
  const pic = given;
  const k = Math.min(STAGE.width / place.width, STAGE.height / place.height, 8);
  const [w, h] = [place.width * k, place.height * k];
  const look = useMemo(() => ({ framing, fill, keepShape }), [framing, fill, keepShape]);
  const gaps = hasGaps(pic, place, framing);
  const big = growth(pic, place, framing);
  const whole = wholeZoom(pic, place);
  const is = framing.stretch ? "stretch" : Math.abs(framing.zoom - 1) < 0.005 ? "fill" : Math.abs(framing.zoom - whole) < 0.005 ? "fit" : "";
  const done = () => q.answer({ framing, fill, sharpen: sharpen && big > 1, keepShape: canCut && keepShape });

  useEffect(() => {
    card.current?.querySelector<HTMLButtonElement>("button.primary")?.focus();
    const key = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        q.answer(null);
      } else if (e.ctrlKey || e.metaKey) {
        e.stopPropagation();
        e.preventDefault();
      }
    };
    window.addEventListener("keydown", key, true);
    return () => window.removeEventListener("keydown", key, true);
  }, [q]);
  // React's own wheel listener cannot stop the page from scrolling.
  useEffect(() => {
    const el = box.current;
    if (!el) return;
    const wheel = (e: WheelEvent) => {
      e.preventDefault();
      const r = el.getBoundingClientRect();
      setFraming((f) => zoomed(pic, place, f, (f.stretch ? 1 : f.zoom) * Math.exp(-e.deltaY / 600), (e.clientX - r.left) / r.width, (e.clientY - r.top) / r.height));
    };
    el.addEventListener("wheel", wheel, { passive: false });
    return () => el.removeEventListener("wheel", wheel);
  }, [pic, place]);
  const drag = (e: React.PointerEvent<HTMLDivElement>) => {
    if (e.button || framing.stretch) return;
    const el = e.currentTarget;
    const r = el.getBoundingClientRect();
    let [x, y] = [e.clientX, e.clientY];
    el.setPointerCapture(e.pointerId);
    const move = (m: PointerEvent) => {
      const [dx, dy] = [(m.clientX - x) / r.width, (m.clientY - y) / r.height];
      [x, y] = [m.clientX, m.clientY];
      setFraming((f) => moved(pic, place, f, dx, dy));
    };
    const end = () => {
      el.removeEventListener("pointermove", move);
      el.removeEventListener("lostpointercapture", end);
    };
    el.addEventListener("pointermove", move);
    el.addEventListener("lostpointercapture", end);
  };
  // The slider goes evenly from half of "whole" to the most.
  const [lo, hi] = [Math.log(whole / 2), Math.log(MOST)];
  const slide = ((Math.log(framing.zoom) - lo) / (hi - lo)) * 100;

  return (
    <div className="ask-dim" onMouseDown={(e) => e.target === e.currentTarget && q.answer(null)}>
      <div className="fr" ref={card} role="dialog" aria-modal aria-label="Fit the picture">
        <header>
          <h3>Fit the picture</h3>
          <button className="icon-btn" aria-label="Close" title="Close (Esc)" onClick={() => q.answer(null)}>
            <X size={17} />
          </button>
        </header>
        <div className="fr-body">
          <div className="fr-left">
            <div className="fr-stage" style={{ height: STAGE.height }}>
              <div
                ref={box}
                className={"fr-box" + (framing.stretch ? "" : " grab")}
                style={{ width: w, height: h }}
                tabIndex={0}
                aria-label="The picture in its place. Arrow keys move it, plus and minus zoom."
                onPointerDown={drag}
                onDoubleClick={() => setFraming(FILL)}
                onKeyDown={(e) => {
                  const d = { ArrowLeft: [-0.02, 0], ArrowRight: [0.02, 0], ArrowUp: [0, -0.02], ArrowDown: [0, 0.02] }[e.key];
                  if (d) setFraming((f) => moved(pic, place, f, d[0], d[1]));
                  else if (e.key === "+" || e.key === "=") setFraming((f) => zoomed(pic, place, f, f.zoom * 1.1));
                  else if (e.key === "-") setFraming((f) => zoomed(pic, place, f, f.zoom / 1.1));
                  else return;
                  e.preventDefault();
                }}
              >
                <Result img={img} place={place} look={look} w={w} h={h} label={`${place.name} with the new picture`} />
              </div>
            </div>
            {places.length > 1 && (
              <div className="fr-strip">
                {places.slice(0, 24).map((p, i) => {
                  const s = 52 / Math.max(p.width, p.height);
                  return (
                    <button key={p.path} className={i === at ? "on" : ""} aria-pressed={i === at} title={`${p.name}, ${p.width}×${p.height}`} onClick={() => setAt(i)}>
                      <Result img={img} place={p} look={look} w={p.width * s} h={p.height * s} />
                    </button>
                  );
                })}
                {places.length > 24 && <span className="muted small">and {places.length - 24} more</span>}
              </div>
            )}
          </div>
          <div className="fr-side">
            <div>
              <b className="fr-name">{place.name}</b>
              <p className="muted small">
                Your picture is {pic.width}×{pic.height}. The game shows {place.width}×{place.height}.
              </p>
            </div>
            <div className="seg" role="group" aria-label="How it fits">
              <button className={is === "fill" ? "on" : ""} aria-pressed={is === "fill"} title="No empty space. What sticks out is cut off." onClick={() => setFraming(FILL)}>
                Fill
              </button>
              <button className={is === "fit" ? "on" : ""} aria-pressed={is === "fit"} title="All of the picture, with space beside it" onClick={() => setFraming({ ...FILL, zoom: whole })}>
                Whole
              </button>
              <button className={is === "stretch" ? "on" : ""} aria-pressed={is === "stretch"} title="Pulled to the shape of its place" onClick={() => setFraming({ ...FILL, stretch: true })}>
                Stretch
              </button>
            </div>
            <label className="fr-zoom">
              <span>Size</span>
              <input type="range" min={0} max={100} step={0.5} disabled={framing.stretch} value={Number.isFinite(slide) ? slide : 50} aria-valuetext={`${Math.round(framing.zoom * 100)}%`} onChange={(e) => setFraming((f) => zoomed(pic, place, f, Math.exp(lo + ((hi - lo) * +e.target.value) / 100)))} />
              <em>{framing.stretch ? "" : `${Math.round(framing.zoom * 100)}%`}</em>
            </label>
            {gaps && (
              <div className="fr-row">
                <span>Empty space</span>
                <div className="seg" role="group" aria-label="Empty space">
                  <button className={fill ? "" : "on"} aria-pressed={!fill} disabled={solid} title={solid ? "This picture of the game cannot be see-through" : undefined} onClick={() => setFill(null)}>
                    Clear
                  </button>
                  <button className={fill ? "on" : ""} aria-pressed={!!fill} onClick={() => setFill((f) => f ?? (img ? edgeColor(img) : [0, 0, 0]))}>
                    Color
                  </button>
                </div>
                {fill && <input type="color" aria-label="Color of the empty space" value={hex(fill)} onChange={(e) => setFill(rgb(e.target.value))} />}
              </div>
            )}
            {big > 1.02 && (
              <label className="vfx-check" title="Makes edges crisp again after the picture was made larger">
                <input type="checkbox" checked={sharpen} onChange={(e) => setSharpen(e.target.checked)} /> Sharpen: it is made {big.toFixed(1)}× larger
              </label>
            )}
            {canCut && !gaps && (
              <label className="vfx-check" title="Your picture has no see-through parts, the old one has">
                <input type="checkbox" checked={keepShape} onChange={(e) => setKeepShape(e.target.checked)} /> Cut it to the old picture's outline
              </label>
            )}
            {big > 2.5 && <p className="fr-warn">This picture is small for its place and will look soft. One of at least {Math.round(place.width / 1.2)}×{Math.round(place.height / 1.2)} looks better.</p>}
            <span className="tb-space" />
            <p className="muted small">Drag the picture to move it, scroll to zoom.</p>
            <div className="fr-acts">
              <button onClick={() => q.answer(null)}>Cancel</button>
              <button className="primary" disabled={!img} onClick={done}>
                {places.length > 1 ? `Replace ${places.length} pictures` : "Replace"}
              </button>
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}
