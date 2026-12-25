import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { loadTexture } from "../lib/backend";
import { applyRecolor, changesNothing, type Recolor, type Rgb } from "../vfx/color";
import { defaultInputs, extract, gradientAt, Sim, type Config, type Ctx, type Look, type P, type V3 } from "../vfx/sim";
import { GlView, type Sprite } from "../vfx/gl";
import { loadLayers, type Loaded } from "../vfx/layers";
import { frameAt } from "../vfx/sheet";

type Props = {
  /** `.vpcf_c` path inside the open VPK. */
  path: string;
  recolor: Recolor;
  width: number;
  height: number;
  /** Draw the original on the left and the recolored one on the right. */
  compare?: boolean;
  zoom?: number;
  playing?: boolean;
  /** Change this number to restart the effect. */
  restart?: number;
  /** The value the game would give the effect's control points (ability size, length). */
  size?: number;
  onFound?: (found: string[] | null, error?: string) => void;
  /** Every particle file that is playing: the effect and its child effects. */
  onLayers?: (paths: string[], unread: number) => void;
  /** Effects already changed in the mod: shown as they are now until `recolor` changes something. */
  edits?: ReadonlyMap<string, { hidden?: boolean }>;
  /** Another text with every change of the effect editor, which the original shows too. */
  made?: string;
  /** Draw on the GPU (WebGL 2): HDR glow, bloom, a floor lit by the effect. Falls back to 2D when not available. */
  gl?: boolean;
  /** Frames per second at most (thumbnails use less, to spare the PC). */
  maxFps?: number;
  /** When not playing, show the effect this many seconds in (a still picture for thumbnails). */
  posterTime?: number;
};

/** One particle system of the effect: the file itself or one of its child effects. */
type Layer = { path: string; delay: number; sim: Sim; sprite: Sprite; tints: Map<string, HTMLCanvasElement> };

/** The effect and its child effects as the preview plays them, with the mod's edits or without. */
const read = (path: string, size: number, edited: boolean) =>
  loadLayers(path, async (p) => extract(JSON.parse(await invoke<string>("vfx_data", { path: p, edited })), { ...defaultInputs, cpValue: size }));

/** Sims for the layers, each child linked to its parent's sim. */
function simsFor(loaded: Loaded<Config>[]): Sim[] {
  const sims = loaded.map((l) => new Sim(l.cfg));
  sims.forEach((s, i) => {
    s.autoReset = false;
    s.parent = loaded[i].parent >= 0 ? sims[loaded[i].parent] : null;
  });
  return sims;
}

/** When a composite effect is over and should start again (null = it never ends by itself). */
function compositeCycle(layers: { delay: number; sim: Sim }[]): number | null {
  const finite = layers.filter((l) => l.sim.cfg.emits && l.sim.finite);
  return finite.length ? Math.max(...finite.map((l) => l.delay + l.sim.cycle)) : null;
}

function softCircle(): HTMLCanvasElement {
  const c = document.createElement("canvas");
  c.width = c.height = 64;
  const x = c.getContext("2d")!;
  const g = x.createRadialGradient(32, 32, 0, 32, 32, 32);
  g.addColorStop(0, "rgba(255,255,255,1)");
  g.addColorStop(0.4, "rgba(255,255,255,0.5)");
  g.addColorStop(1, "rgba(255,255,255,0)");
  x.fillStyle = g;
  x.fillRect(0, 0, 64, 64);
  return c;
}

/** The layer's texture (with its sprite-sheet frames), times the renderer's gradient if it has one. */
async function spriteFor(cfg: Config): Promise<Sprite> {
  let img: HTMLCanvasElement | null = null;
  let sheet: Sprite["sheet"] = null;
  if (cfg.texture) {
    try {
      const file = cfg.texture.endsWith("_c") ? cfg.texture : cfg.texture + "_c";
      const p = await loadTexture(file, 256);
      const im = new Image();
      im.src = p.data_url;
      await im.decode();
      img = document.createElement("canvas");
      img.width = im.naturalWidth;
      img.height = im.naturalHeight;
      img.getContext("2d")!.drawImage(im, 0, 0);
      if (p.sheet?.length) sheet = p.sheet;
      // Layered textures (e.g. a glow times a noise): multiply them in, when the main one is not a sprite sheet.
      if (!sheet) {
        for (const extra of cfg.extraTextures) {
          try {
            const q = await loadTexture(extra.endsWith("_c") ? extra : extra + "_c", 256);
            const ei = new Image();
            ei.src = q.data_url;
            await ei.decode();
            if (q.sheet && q.sheet.length > 1) continue;
            const t = document.createElement("canvas");
            t.width = img.width;
            t.height = img.height;
            const tx = t.getContext("2d")!;
            tx.drawImage(ei, 0, 0, img.width, img.height);
            const ed = tx.getImageData(0, 0, img.width, img.height).data;
            const mx = img.getContext("2d")!;
            const md = mx.getImageData(0, 0, img.width, img.height);
            for (let i = 0; i < md.data.length; i += 4) {
              const k = Math.max(ed[i], ed[i + 1], ed[i + 2]) / 255; // brightness of the layer
              md.data[i] *= k;
              md.data[i + 1] *= k;
              md.data[i + 2] *= k;
              md.data[i + 3] *= Math.min(1, (ed[i + 3] / 255) * 0.5 + k * 0.5);
            }
            mx.putImageData(md, 0, 0);
          } catch {
            /* an extra layer that cannot be read is left out */
          }
        }
      }
    } catch {
      img = null; // texture not found or not readable
    }
  }
  const grad = cfg.render.gradient;
  if (grad) {
    // A gradient across the width (U), replacing or multiplying the texture.
    const w = img?.width ?? 64, h = img?.height ?? 64;
    const g = document.createElement("canvas");
    g.width = w;
    g.height = h;
    const x = g.getContext("2d")!;
    if (img) x.drawImage(img, 0, 0);
    const data = img ? x.getImageData(0, 0, w, h) : x.createImageData(w, h);
    for (let px = 0; px < w; px++) {
      const c = gradientAt(grad, (px + 0.5) / w) ?? [255, 255, 255];
      const k = (c[0] + c[1] + c[2]) / 765;
      for (let py = 0; py < h; py++) {
        const i = (py * w + px) * 4;
        if (img) {
          data.data[i] *= k;
          data.data[i + 1] *= k;
          data.data[i + 2] *= k;
          data.data[i + 3] *= k;
        } else {
          data.data[i] = data.data[i + 1] = data.data[i + 2] = data.data[i + 3] = Math.round(k * 255);
        }
      }
    }
    x.putImageData(data, 0, 0);
    img = g;
  }
  return { img: img ?? softCircle(), sheet };
}

/** The sprite-sheet frame a particle shows now, in pixels of the texture. */
function frameOf(sp: Sprite, cfg: Config, p: P, lk: Look): [number, number, number, number] {
  const W = sp.img.width, H = sp.img.height;
  const [u0, v0, u1, v1] = frameAt(sp.sheet, p.seq, cfg.render, lk) ?? [0, 0, 1, 1];
  return [u0 * W, v0 * H, Math.max(1, (u1 - u0) * W), Math.max(1, (v1 - v0) * H)];
}

/** Camera: turned around the vertical axis (yaw) and looking down (pitch), in degrees. */
const CAMERA0 = { yaw: 35, pitch: 24 };

const cross = (a: V3, b: V3): V3 => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
const unit = (v: V3): V3 => {
  const l = Math.hypot(v[0], v[1], v[2]);
  return l > 1e-9 ? [v[0] / l, v[1] / l, v[2] / l] : [0, 0, 1];
};

/** Live, approximate playback of one particle file (see src/vfx/sim.ts for what it covers). */
export default function EffectPreview({ path, recolor, width, height, compare = false, zoom = 1, playing = true, restart = 0, size = defaultInputs.cpValue, onFound, onLayers, gl = false, maxFps = 60, posterTime = 0, edits, made }: Props) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const live = useRef({ recolor, compare, zoom, playing, maxFps });
  live.current = { recolor, compare, zoom, playing, maxFps };
  const layers = useRef<Layer[] | null>(null);
  // The same effect with the mod's edits, when it has any.
  const edited = useRef<Layer[] | null>(null);
  /** What "after" shows instead of the recolored layers. */
  const after = () => (changesNothing(live.current.recolor) ? edited.current : null);
  const clock = useRef(0);
  const camera = useRef({ ...CAMERA0 });
  const drag = useRef<{ x: number; y: number; yaw: number; pitch: number } | null>(null);
  // How big the effect gets: horizontal reach, height above and depth below the ground.
  const extent = useRef({ h: 60, up: 60, down: 20 });
  const [state, setState] = useState<"loading" | "ready" | "error">("loading");
  const [msg, setMsg] = useState("");
  const [glFailed, setGlFailed] = useState(false);
  const wrap = useRef<HTMLDivElement>(null);
  // Only draw while the preview is on screen (not scrolled away, not on a hidden page).
  const visible = useRef(false);
  useEffect(() => {
    const el = wrap.current;
    if (!el) return;
    const io = new IntersectionObserver((es) => (visible.current = es.some((e) => e.isIntersecting)));
    io.observe(el);
    return () => io.disconnect();
  }, []);
  // A new picture is only needed while playing, or when something about the view changed.
  const loadedAt = useRef(0);
  const useGl = gl && !glFailed;

  // Load the effect and its child effects, build a sim for each, and measure how big the
  // whole effect gets so it can be framed.
  useEffect(() => {
    let stale = false;
    setState("loading");
    layers.current = null;
    edited.current = null;
    (async () => {
      try {
        const { layers: loaded, unread } = await read(path, size, false);
        // Frame on where most particles are (90%), so a few far-flying sparks do not shrink the rest.
        const hs: number[] = [], ups: number[] = [], downs: number[] = [];
        const probeSims = simsFor(loaded);
        const probe = loaded.map((l, i) => ({ delay: l.delay, sim: probeSims[i] }));
        const end = Math.min(6, compositeCycle(probe) ?? 4);
        for (let t = 0; t < end; t += 1 / 30) {
          for (const l of probe) {
            if (t < l.delay) continue;
            l.sim.step(1 / 30);
            if (!l.sim.cfg.draws || l.sim.cfg.render.kind === "light") continue;
            for (const p of l.sim.parts) {
              const r = l.sim.look(p).r * (l.sim.cfg.render.kind === "sprite" ? 0.6 : 0.3);
              hs.push(Math.hypot(p.x, p.y) + r);
              ups.push(p.z + r);
              downs.push(-p.z + r);
            }
          }
        }
        const pct = (a: number[], d: number) => {
          if (!a.length) return d;
          a.sort((x, y) => x - y);
          return Math.max(d, a[Math.floor(a.length * 0.9)]);
        };
        const ext = { h: pct(hs, 40), up: pct(ups, 40), down: pct(downs, 0) };
        const sprites = await Promise.all(loaded.map((l) => spriteFor(l.cfg)));
        if (stale) return;
        extent.current = ext;
        clock.current = 0;
        const sims = simsFor(loaded);
        layers.current = loaded.map((l, i) => ({ path: l.path, delay: l.delay, sim: sims[i], sprite: sprites[i], tints: new Map() }));
        // A still picture a little way into the effect, for when it is not playing.
        for (let t = 0; t < posterTime; t += 1 / 30) {
          clock.current += 1 / 30;
          for (const l of layers.current) if (clock.current >= l.delay) l.sim.step(1 / 30);
        }
        loadedAt.current++;
        setState("ready");
        const root = loaded[0].cfg;
        const extra = loaded.length > 1 ? [`playing ${loaded.length} systems (with child effects)`] : [];
        const kids = loaded.slice(1).flatMap((l) => l.cfg.found.filter((f) => f.includes("not drawn") || f.includes("guessed")));
        onFound?.([...new Set([...root.found, ...kids, ...extra])]);
        onLayers?.(loaded.map((l) => l.path), unread);
      } catch (e) {
        if (stale) return;
        setState("error");
        setMsg(String(e));
        onFound?.(null, String(e));
        onLayers?.([], 0);
      }
    })();
    return () => {
      stale = true;
    };
  }, [path, size, made]);

  useEffect(() => {
    const none = () => {
      edited.current = null;
      loadedAt.current++;
    };
    if (state !== "ready" || !edits || !layers.current?.some((l) => edits.has(l.path))) return none();
    let stale = false;
    (async () => {
      const { layers: loaded } = await read(path, size, true);
      const sprites = await Promise.all(loaded.map((l) => spriteFor(l.cfg)));
      if (stale) return;
      const sims = simsFor(loaded);
      const made: Layer[] = loaded.map((l, i) => ({ path: l.path, delay: l.delay, sim: sims[i], sprite: sprites[i], tints: new Map() }));
      // Catch up with the unedited one.
      for (let t = 0; t < clock.current; t += 1 / 30) for (const l of made) if (t >= l.delay) l.sim.step(1 / 30);
      edited.current = made;
      loadedAt.current++;
    })().catch(() => !stale && none());
    return () => {
      stale = true;
    };
  }, [state, edits, path, size]);

  const resetAll = () => {
    clock.current = 0;
    for (const l of [...(layers.current ?? []), ...(edited.current ?? [])]) l.sim.reset();
    loadedAt.current++;
  };

  /** Whether to draw this frame: on screen, within the frame rate, and something to show. */
  const gate = () => {
    let lastDraw = 0;
    let lastSig = "";
    return (now: number): boolean => {
      if (!visible.current || document.hidden) return false;
      if (now - lastDraw < 1000 / live.current.maxFps - 2) return false;
      const L = live.current;
      const sig = JSON.stringify([L.recolor, L.compare, L.zoom, camera.current, loadedAt.current]);
      if (!L.playing && sig === lastSig) return false;
      lastSig = sig;
      lastDraw = now;
      return true;
    };
  };

  useEffect(resetAll, [restart]);

  /** Move the effect on by dt seconds (when playing), starting it again when it is over. */
  const advance = (dt: number) => {
    const all = layers.current;
    if (!all || !live.current.playing) return;
    clock.current += dt;
    const end = compositeCycle(all);
    if (end != null && clock.current > end) resetAll();
    for (const l of [...all, ...(edited.current ?? [])]) if (clock.current >= l.delay) l.sim.step(dt);
  };

  // GPU renderer
  useEffect(() => {
    const cv = canvas.current;
    if (!cv || !useGl) return;
    let view: GlView;
    try {
      view = new GlView(cv);
    } catch (e) {
      console.warn("GPU preview not available, using the 2D one:", e);
      setGlFailed(true);
      return;
    }
    let raf = 0, last = performance.now();
    const ok = gate();
    const frame = (now: number) => {
      raf = requestAnimationFrame(frame);
      if (!ok(now)) return;
      const dt = Math.min(0.05, (now - last) / 1000);
      last = now;
      advance(dt);
      const all = layers.current ?? [];
      const L = live.current;
      try {
        view.render(all, width, height, {
          compare: L.compare,
          zoom: L.zoom,
          yaw: camera.current.yaw,
          pitch: camera.current.pitch,
          extent: extent.current,
          recolor: (c, age01) => applyRecolor(c, live.current.recolor, age01),
          edited: after(),
        });
      } catch (e) {
        console.warn("GPU preview failed, using the 2D one:", e);
        cancelAnimationFrame(raf);
        setGlFailed(true);
      }
    };
    raf = requestAnimationFrame(frame);
    return () => {
      cancelAnimationFrame(raf);
      view.dispose();
    };
  }, [width, height, useGl]);

  useEffect(() => {
    const cv = canvas.current;
    if (!cv || useGl) return;
    const main = cv.getContext("2d")!;
    let ctx = main;
    // Additive (glowing) layers are drawn here too, then blurred onto the picture: bloom.
    const glowCv = document.createElement("canvas");
    glowCv.width = width;
    glowCv.height = height;
    const gctx = glowCv.getContext("2d")!;
    let raf = 0, last = performance.now();

    /** The texture times a color, with the renderer's overbright (the game's glow: colors past 1 clip toward white). */
    function tint(layer: Layer, rgb: Rgb, ob: number): HTMLCanvasElement {
      const obq = Math.round(Math.min(16, Math.max(0.25, ob)) * 4) / 4;
      const key = `${rgb[0] >> 3},${rgb[1] >> 3},${rgb[2] >> 3},${obq}`;
      const hit = layer.tints.get(key);
      if (hit) return hit;
      if (layer.tints.size > 400) layer.tints.clear();
      const base = layer.sprite.img;
      const c = document.createElement("canvas");
      c.width = base.width;
      c.height = base.height;
      const x = c.getContext("2d")!;
      x.drawImage(base, 0, 0);
      const d = x.getImageData(0, 0, c.width, c.height);
      const kr = (rgb[0] / 255) * obq, kg = (rgb[1] / 255) * obq, kb = (rgb[2] / 255) * obq;
      for (let i = 0; i < d.data.length; i += 4) {
        // Past full brightness a channel does not just clip: the color keeps its hue and
        // runs toward white (like the game's HDR glow after tone mapping).
        const r = (d.data[i] / 255) * kr, g = (d.data[i + 1] / 255) * kg, b = (d.data[i + 2] / 255) * kb;
        const m = Math.max(r, g, b);
        if (m <= 1) {
          d.data[i] = r * 255;
          d.data[i + 1] = g * 255;
          d.data[i + 2] = b * 255;
        } else {
          const w = (1 - 1 / m) * 0.5;
          d.data[i] = (r / m + (1 - r / m) * w) * 255;
          d.data[i + 1] = (g / m + (1 - g / m) * w) * 255;
          d.data[i + 2] = (b / m + (1 - b / m) * w) * 255;
        }
      }
      x.putImageData(d, 0, 0);
      layer.tints.set(key, c);
      return c;
    }

    function scene(all: Layer[], ox: number, w: number, recolored: boolean) {
      const e = extent.current;
      const cam = camera.current;
      const yaw = cam.yaw * (Math.PI / 180), pitch = cam.pitch * (Math.PI / 180);
      const cy = Math.cos(yaw), sy = Math.sin(yaw), cp = Math.cos(pitch), sp = Math.sin(pitch);
      // Fit the effect's box on screen at this angle.
      const upE = e.up * cp + e.h * sp, downE = e.down * cp + e.h * sp;
      const fit = Math.min((w * 0.46) / e.h, (height * 0.86) / Math.max(1, upE + downE));
      const scale = Math.max(0.01, Math.min(10, fit)) * live.current.zoom;
      const oy = (height - (upE + downE) * fit) / 2 + upE * fit;
      // Gentle perspective: the camera sits a few effect-sizes away.
      const D = Math.max(e.h, e.up) * 3.5;
      const proj = (x: number, y: number, z: number): [number, number, number] => {
        const rx = x * cy - y * sy, ry = x * sy + y * cy;
        const up = z * cp + ry * sp, depth = ry * cp - z * sp;
        const k = D / Math.max(D * 0.2, D + depth);
        return [ox + rx * scale * k, oy - up * scale * k, k];
      };

      ctx = main;
      ctx.save();
      ctx.beginPath();
      ctx.rect(ox - w / 2, 0, w, height);
      ctx.clip();

      // Ground: a lit floor with a grid, so dark smoke shows the way it does over a level.
      ctx.globalCompositeOperation = "source-over";
      ctx.globalAlpha = 1;
      const step = Math.pow(10, Math.floor(Math.log10(e.h))) * (e.h / Math.pow(10, Math.floor(Math.log10(e.h))) > 4 ? 1 : 0.5);
      const G = Math.ceil((e.h * 1.6) / step) * step;
      const F = G * 6;
      const floor = [proj(-F, -F, 0), proj(F, -F, 0), proj(F, F, 0), proj(-F, F, 0)];
      const c0 = proj(0, 0, 0);
      const fg = ctx.createRadialGradient(c0[0], c0[1], 0, c0[0], c0[1], Math.max(w, height) * 0.8);
      fg.addColorStop(0, "#4a4f57");
      fg.addColorStop(1, "#2b2f36");
      ctx.fillStyle = fg;
      ctx.beginPath();
      floor.forEach((q, i) => (i ? ctx.lineTo(q[0], q[1]) : ctx.moveTo(q[0], q[1])));
      ctx.closePath();
      if (cam.pitch > 0) ctx.fill();
      ctx.strokeStyle = "rgba(200,210,225,0.10)";
      ctx.lineWidth = 1;
      ctx.beginPath();
      for (let g = -G; g <= G + 1e-6; g += step) {
        const a = proj(g, -G, 0), b = proj(g, G, 0), c = proj(-G, g, 0), d = proj(G, g, 0);
        ctx.moveTo(a[0], a[1]);
        ctx.lineTo(b[0], b[1]);
        ctx.moveTo(c[0], c[1]);
        ctx.lineTo(d[0], d[1]);
      }
      ctx.stroke();

      const ob = (l: Layer) => l.sim.cfg.render.overbright({ age01: 0, age: 0, num01: 0, t: l.sim.t, rnd: 0.5 } as Ctx);
      const color = (lk: Look, lit = 1): Rgb => {
        const base: Rgb = [Math.min(255, Math.round(lk.c[0] * lit)), Math.min(255, Math.round(lk.c[1] * lit)), Math.min(255, Math.round(lk.c[2] * lit))];
        return recolored ? applyRecolor(base, live.current.recolor, lk.age01) : base;
      };

      const drawLayer = (layer: Layer) => {
        const s = layer.sim;
        const cfg = s.cfg;
        if (!cfg.draws || !s.parts.length) return;
        const R = cfg.render;
        ctx.globalCompositeOperation = R.additive ? "lighter" : "source-over";
        const glow = ob(layer);
        // Blended (smoke, debris) particles are lit by the level in game; additive ones glow by themselves.
        const lit = R.additive ? 1 : 1.5;
        const looks = s.parts.map((p) => ({ p, lk: s.look(p), at: proj(p.x, p.y, p.z) }));

        if (R.kind === "light") {
          // A light shows as the pool it casts on the floor.
          ctx.globalCompositeOperation = "lighter";
          for (const { p, lk } of looks) {
            const rad = lk.r * R.lightRadius;
            if (rad <= 0) continue;
            // Light brightness comes from its intensity and color; particle alpha is not used by lights.
            const k = Math.min(0.85, R.lightIntensity * 0.22 * Math.max(0, 1 - Math.abs(p.z) / rad));
            if (k <= 0.01) continue;
            const sc = R.lightColor ? (R.lightColor.some((x) => x > 1) ? R.lightColor.map((x) => x / 255) : R.lightColor) : [1, 1, 1];
            const lc = [lk.c[0] * sc[0], lk.c[1] * sc[1], lk.c[2] * sc[2]] as V3;
            const col = color({ ...lk, c: lc });
            const c = proj(p.x, p.y, 0), ax = proj(p.x + rad, p.y, 0), ay = proj(p.x, p.y + rad, 0);
            ctx.setTransform(ax[0] - c[0], ax[1] - c[1], ay[0] - c[0], ay[1] - c[1], c[0], c[1]);
            const g = ctx.createRadialGradient(0, 0, 0, 0, 0, 1);
            g.addColorStop(0, `rgba(${col[0]},${col[1]},${col[2]},${k})`);
            g.addColorStop(0.5, `rgba(${col[0]},${col[1]},${col[2]},${k * 0.35})`);
            g.addColorStop(1, `rgba(${col[0]},${col[1]},${col[2]},0)`);
            ctx.globalAlpha = 1;
            ctx.fillStyle = g;
            ctx.beginPath();
            ctx.arc(0, 0, 1, 0, Math.PI * 2);
            ctx.fill();
          }
          ctx.setTransform(1, 0, 0, 1, 0, 0);
          return;
        }

        if (R.kind === "rope") {
          looks.sort((a, b) => a.p.idx - b.p.idx);
          const perSeg = R.ropeTiles != null ? R.ropeTiles / Math.max(1, looks.length - 1) : null;
          let v = 0;
          for (let i = 0; i + 1 < looks.length; i++) {
            const A = looks[i], B = looks[i + 1];
            const pa: V3 = [A.p.x, A.p.y, A.p.z], pb: V3 = [B.p.x, B.p.y, B.p.z];
            const seg: V3 = [pb[0] - pa[0], pb[1] - pa[1], pb[2] - pa[2]];
            const len = Math.hypot(...seg);
            if (len < 1e-3) continue;
            const half = ((A.lk.r + B.lk.r) / 2) * R.radiusScale;
            const tiles = perSeg ?? len / R.ropeWorldSize;
            let o0: [number, number], ax: [number, number], ay: [number, number];
            if (R.orientation === "screen") {
              const dx = B.at[0] - A.at[0], dy = B.at[1] - A.at[1], dl = Math.hypot(dx, dy) || 1;
              const hw = half * scale * A.at[2];
              const px = (-dy / dl) * hw, py = (dx / dl) * hw;
              o0 = [A.at[0] - px, A.at[1] - py];
              ax = [2 * px, 2 * py];
              ay = [dx, dy];
            } else {
              const n: V3 = R.orientation === "flat" ? [0, 0, 1] : A.lk.n;
              const wd = unit(cross(seg, n));
              const a0 = proj(pa[0] - wd[0] * half, pa[1] - wd[1] * half, pa[2] - wd[2] * half);
              const a1 = proj(pa[0] + wd[0] * half, pa[1] + wd[1] * half, pa[2] + wd[2] * half);
              const b0 = proj(pb[0] - wd[0] * half, pb[1] - wd[1] * half, pb[2] - wd[2] * half);
              o0 = [a0[0], a0[1]];
              ax = [a1[0] - a0[0], a1[1] - a0[1]];
              ay = [b0[0] - a0[0], b0[1] - a0[1]];
            }
            const img = tint(layer, color(A.lk, lit), glow);
            const H = img.height, W = img.width;
            const f0 = v - Math.floor(v);
            const rows = tiles >= 1 ? H : Math.max(1, Math.min(H * (1 - f0), H * tiles));
            const sy0 = tiles >= 1 ? 0 : Math.min(H - 1, f0 * H);
            v += tiles;
            ctx.globalAlpha = A.lk.a;
            ctx.setTransform(ax[0], ax[1], ay[0], ay[1], o0[0], o0[1]);
            ctx.drawImage(img, 0, sy0, W, rows, 0, 0, 1, 1.02);
          }
          ctx.setTransform(1, 0, 0, 1, 0, 0);
          return;
        }

        // Sprites and trails. Blended (not additive) particles are drawn far to near.
        if (!R.additive) looks.sort((a, b) => a.at[2] - b.at[2]);
        for (const { p, lk, at } of looks) {
          if (lk.a <= 0.003 || lk.r <= 0) continue;
          const img = tint(layer, color(lk, lit), glow);
          const [fx, fy, fw, fh] = frameOf(layer.sprite, cfg, p, lk);
          let a = lk.a;
          if (R.kind === "trail") {
            const sp = Math.hypot(p.vx, p.vy, p.vz);
            const len = Math.max(R.minLength, Math.min(R.maxLength, sp * lk.trail));
            const d: V3 = sp > 1e-6 ? [p.vx / sp, p.vy / sp, p.vz / sp] : [0, 0, 1];
            const back = len * (1 - R.forwardShift), ahead = len * R.forwardShift;
            const tail = proj(p.x - d[0] * back, p.y - d[1] * back, p.z - d[2] * back);
            const head = ahead > 0 ? proj(p.x + d[0] * ahead, p.y + d[1] * ahead, p.z + d[2] * ahead) : at;
            const dx = head[0] - tail[0], dy = head[1] - tail[1], dl = Math.hypot(dx, dy);
            const hw = Math.max(0.6, lk.r * R.radiusScale * scale * at[2]);
            if (dl < 0.5) {
              ctx.globalAlpha = a;
              ctx.setTransform(1, 0, 0, 1, 0, 0);
              ctx.drawImage(img, fx, fy, fw, fh, at[0] - hw, at[1] - hw, hw * 2, hw * 2);
              continue;
            }
            const px = (-dy / dl) * hw, py = (dx / dl) * hw;
            ctx.globalAlpha = a;
            ctx.setTransform(2 * px, 2 * py, dx, dy, tail[0] - px, tail[1] - py);
            ctx.drawImage(img, fx, fy, fw, fh, 0, 0, 1, 1);
            continue;
          }
          // Sprites: the game limits and fades sprites that fill too much of the screen.
          let rS = lk.r * scale * at[2];
          rS = Math.min(rS, (R.maxSize * height) / 2);
          const frac = (2 * rS) / height;
          if (frac > R.startFadeSize) a *= Math.max(0, 1 - (frac - R.startFadeSize) / Math.max(1e-3, R.endFadeSize - R.startFadeSize));
          if (a <= 0.003) continue;
          if (rS < 0.5) rS = 0.5;
          ctx.globalAlpha = Math.min(1, a);
          const cr = Math.cos(lk.roll), sr = Math.sin(lk.roll);
          if (R.orientation === "screen") {
            ctx.setTransform(cr * rS, sr * rS, -sr * rS, cr * rS, at[0], at[1]);
          } else {
            // Lying in a plane: on the ground, or facing the particle's normal.
            const n: V3 = R.orientation === "flat" ? [0, 0, 1] : lk.n;
            const ref: V3 = Math.abs(n[2]) < 0.95 ? [0, 0, 1] : [1, 0, 0];
            const u = unit(cross(n, ref)), v = cross(n, u);
            const ru: V3 = [u[0] * cr + v[0] * sr, u[1] * cr + v[1] * sr, u[2] * cr + v[2] * sr];
            const rv: V3 = [v[0] * cr - u[0] * sr, v[1] * cr - u[1] * sr, v[2] * cr - u[2] * sr];
            const r = Math.min(lk.r, rS / Math.max(1e-6, scale * at[2]));
            const pu = proj(p.x + ru[0] * r, p.y + ru[1] * r, p.z + ru[2] * r);
            const pv = proj(p.x + rv[0] * r, p.y + rv[1] * r, p.z + rv[2] * r);
            ctx.setTransform(pu[0] - at[0], pu[1] - at[1], pv[0] - at[0], pv[1] - at[1], at[0], at[1]);
          }
          ctx.drawImage(img, fx, fy, fw, fh, -1, -1, 2, 2);
        }
        ctx.setTransform(1, 0, 0, 1, 0, 0);
      };

      gctx.clearRect(ox - w / 2, 0, w, height);
      gctx.save();
      gctx.beginPath();
      gctx.rect(ox - w / 2, 0, w, height);
      gctx.clip();
      for (const layer of all) {
        ctx = main;
        drawLayer(layer);
        const R = layer.sim.cfg.render;
        if (R.additive && R.kind !== "light") {
          ctx = gctx;
          drawLayer(layer);
          ctx = main;
        }
      }
      gctx.restore();
      // Bloom: a tight and a wide blur of the glowing layers, added on top.
      main.setTransform(1, 0, 0, 1, 0, 0);
      main.globalCompositeOperation = "lighter";
      main.filter = `blur(${Math.max(2, height * 0.012)}px)`;
      main.globalAlpha = 0.55;
      main.drawImage(glowCv, 0, 0);
      main.filter = `blur(${Math.max(6, height * 0.045)}px)`;
      main.globalAlpha = 0.4;
      main.drawImage(glowCv, 0, 0);
      main.filter = "none";
      main.globalAlpha = 1;
      main.restore();
    }

    const ok = gate();
    function frame(now: number) {
      raf = requestAnimationFrame(frame);
      if (!ok(now)) return;
      const all = layers.current;
      ctx.setTransform(1, 0, 0, 1, 0, 0);
      ctx.globalAlpha = 1;
      ctx.globalCompositeOperation = "source-over";
      const bg = ctx.createLinearGradient(0, 0, 0, height);
      bg.addColorStop(0, "#1b1f26");
      bg.addColorStop(1, "#262a31");
      ctx.fillStyle = bg;
      ctx.fillRect(0, 0, width, height);
      const dt = Math.min(0.05, (now - last) / 1000);
      last = now;
      if (!all) return;
      advance(dt);
      if (live.current.compare) {
        scene(all, width / 4, width / 2, false);
        scene(after() ?? all, (width * 3) / 4, width / 2, true);
        ctx.globalAlpha = 1;
        ctx.globalCompositeOperation = "source-over";
        ctx.fillStyle = "#2a2e36";
        ctx.fillRect(width / 2 - 0.5, 0, 1, height);
      } else {
        scene(after() ?? all, width / 2, width, true);
      }
    }
    raf = requestAnimationFrame(frame);
    return () => cancelAnimationFrame(raf);
  }, [width, height, useGl]);

  return (
    <div className="fx-wrap" ref={wrap} style={{ width, height }}>
      <canvas
        key={useGl ? "gl" : "2d"}
        ref={canvas}
        width={width}
        height={height}
        style={{ cursor: drag.current ? "grabbing" : "grab", touchAction: "none" }}
        title="Drag to turn the view. Double-click to reset it."
        onPointerDown={(e) => {
          e.currentTarget.setPointerCapture(e.pointerId);
          drag.current = { x: e.clientX, y: e.clientY, ...camera.current };
        }}
        onPointerMove={(e) => {
          const d = drag.current;
          if (!d || e.buttons !== 1) return;
          camera.current = {
            yaw: d.yaw - (e.clientX - d.x) * 0.5,
            pitch: Math.max(-10, Math.min(89, d.pitch + (e.clientY - d.y) * 0.4)),
          };
        }}
        onPointerUp={() => (drag.current = null)}
        onDoubleClick={() => (camera.current = { ...CAMERA0 })}
      />
      {state === "loading" && <span className="fx-msg">Loading…</span>}
      {state === "ready" && edits?.get(path)?.hidden && changesNothing(recolor) && (
        <span className="fx-msg" style={compare ? { left: "50%" } : undefined}>
          Hidden in game
        </span>
      )}
      {state === "error" && <span className="fx-msg fx-bad" title={msg}>Cannot preview</span>}
    </div>
  );
}
