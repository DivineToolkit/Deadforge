// Small pictures of effects at the moment they show the most. Made one after another, kept until files change.
import { useEffect, useState, useSyncExternalStore } from "react";
import { closeEffect, fetchFrames, fetchParts, fetchTexture, openStill } from "./api";
import { EffectScene } from "./scene";

const [WIDTH, HEIGHT] = [112, 84];
/** Textures need no more pixels than this in so small a picture. */
const MOST = 128;
const BRIGHT = 150;

const made = new Map<string, Promise<string | null>>();
let last: Promise<unknown> = Promise.resolve();
let scene: EffectScene | null = null;
/** Raised when every picture has to be made again. */
let round = 0;
const askers = new Set<() => void>();

/** The files are others now. */
export function forgetStills() {
  made.clear();
  round++;
  askers.forEach((ask) => ask());
}
window.addEventListener("df-edits", forgetStills);
const listen = (ask: () => void) => (askers.add(ask), () => void askers.delete(ask));

function studio(): EffectScene {
  if (scene) return scene;
  const host = document.createElement("div");
  Object.assign(host.style, { position: "fixed", left: "-1000px", top: "0", width: `${WIDTH}px`, height: `${HEIGHT}px`, visibility: "hidden" });
  host.setAttribute("aria-hidden", "true");
  document.body.append(host);
  scene = new EffectScene(host);
  scene.floor(false);
  return scene;
}

/** How bright the brightest hundredth of a picture is, 0 to 255. */
async function brightness(url: string): Promise<number> {
  const img = new Image();
  img.src = url;
  await img.decode();
  const c = document.createElement("canvas");
  [c.width, c.height] = [WIDTH, HEIGHT];
  const g = c.getContext("2d", { willReadFrequently: true })!;
  g.drawImage(img, 0, 0, WIDTH, HEIGHT);
  const { data } = g.getImageData(0, 0, WIDTH, HEIGHT);
  const all = Array.from({ length: WIDTH * HEIGHT }, (_, i) => Math.max(data[i * 4], data[i * 4 + 1], data[i * 4 + 2]));
  return all.sort((a, b) => b - a)[Math.floor(all.length / 100)];
}

async function make(path: string): Promise<string | null> {
  const info = await openStill(path);
  const session = info.session;
  if (session == null) return null;
  try {
    if (!info.probe?.most_drawn) return null;
    const textures = await Promise.all(info.textures.map((t, i) => (t.error ? null : fetchTexture(session, i, MOST).catch(() => null))));
    const models = await Promise.all(info.models.map((_, i) => fetchParts(session, i).catch(() => null)));
    const { frames } = await fetchFrames(session, info.probe.best, 1);
    const s = studio();
    s.load(info, textures, models);
    s.aim(info.probe);
    if (frames[0]) s.aimAt(frames[0]);
    s.show(frames[0] ?? null);
    s.exposure(1);
    let picture = s.picture();
    // A dark one would look empty at this size.
    const light = await brightness(picture);
    if (light < BRIGHT) {
      s.exposure(Math.min(8, (BRIGHT / Math.max(light, 1)) ** 2.2));
      picture = s.picture();
    }
    s.clear();
    return picture;
  } finally {
    void closeEffect(session).catch(() => {});
  }
}

/** How many places show each effect now. */
const wanted = new Map<string, number>();
const want = (path: string, by: number) => wanted.set(path, (wanted.get(path) ?? 0) + by);

function still(path: string): Promise<string | null> {
  const known = made.get(path);
  if (known) return known;
  const job: Promise<string | null> = last.then(() => {
    // Nobody looks any more when its turn comes.
    if (made.get(path) !== job) return null;
    if (!wanted.get(path)) return void made.delete(path), null;
    return make(path).catch(() => null);
  });
  made.set(path, job);
  last = job;
  return job;
}

/** The picture of an effect: undefined while it is made, null when there is nothing to see. */
export function useStill(path: string | null): string | null | undefined {
  const now = useSyncExternalStore(listen, () => round);
  const [got, setGot] = useState<{ path: string; url: string | null } | null>(null);
  useEffect(() => {
    if (!path) return;
    let live = true;
    want(path, 1);
    void still(path).then((url) => live && setGot({ path, url }));
    return () => {
      live = false;
      want(path, -1);
    };
  }, [path, now]);
  return got && got.path === path ? got.url : undefined;
}
