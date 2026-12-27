// Small pictures of effects, still at the moment they show the most, or moving. Made one after another, kept until the
// files they show change.
import { useEffect, useState, useSyncExternalStore } from "react";
import { closeEffect, editedFiles, fetchFrames, fetchParts, fetchTexture, openStill } from "./api";
import type { Playable, Probe } from "./info";
import type { Frame } from "./packet";
import { clipTicks } from "./clip";
import { EffectScene } from "./scene";
import { changedFiles, overLimit, touched, type Edited } from "./stale";
import type { Known } from "./tree";

const [WIDTH, HEIGHT] = [160, 120];
/** Textures need no more pixels than this in so small a picture. */
const MOST = 128;
const BRIGHT = 150;
/** Moving pictures kept; each takes some hundred kilobytes. */
const CLIPS = 120;
/** Still ones kept, of some ten kilobytes each. */
const STILLS = 3000;

/** Pictures beside each other in one, and how long all of them take. */
export type Clip = { url: string; count: number; seconds: number };
type Kind = "still" | "clip";
type Made = string | Clip | null;
type Job = { key: string; path: string; kind: Kind; done: (m: Made) => void };

const made = new Map<string, Promise<Made>>();
const clips = new Map<string, Clip>();
/** Those that could not be made, which is not the same as nothing to see. */
const failed = new Set<string>();
let queue: Job[] = [];
let busy = false;
let scene: EffectScene | null = null;
/** Raised when every picture has to be made again, and when those of one effect have. */
let round = 0;
const rounds = new Map<string, number>();
const roundOf = (path: string | null) => round + (rounds.get(path ?? "") ?? 0);
const askers = new Set<() => void>();

/** Drops the pictures of these effects, or all of them. */
function forget(paths?: Set<string>) {
  const gone = (path: string) => !paths || paths.has(path);
  for (const key of [...made.keys()]) if (gone(key.slice(key.indexOf(" ") + 1))) made.delete(key);
  for (const [key, c] of [...clips]) {
    if (!gone(key.slice(key.indexOf(" ") + 1))) continue;
    URL.revokeObjectURL(c.url);
    clips.delete(key);
  }
  const late = queue.filter((j) => gone(j.path));
  queue = queue.filter((j) => !gone(j.path));
  late.forEach((j) => j.done(null));
  if (paths) paths.forEach((p) => rounds.set(p, (rounds.get(p) ?? 0) + 1));
  else round++;
  askers.forEach((ask) => ask());
}

/** What the edits held when the pictures were made; null when that is not known. */
let before: Edited | null = null;
let known: Map<string, Known> | null = null;
/** Changed after `known` was read. */
let since = new Set<string>();
let looking: Promise<void> = Promise.resolve();

/** The files are others now: another mod, or the game after an update. */
export function forgetStills() {
  before = null;
  forget();
  looking = looking.then(async () => void (before = await editedFiles().catch(() => null)));
}
/** What starts what, as the files are now. */
export function stillsKnow(index: Map<string, Known> | null) {
  known = index;
  since = new Set();
}
window.addEventListener("df-edits", () => {
  // An edit before the first look: nobody can say what it changed.
  const blind = !before;
  if (blind) forget();
  looking = looking.then(async () => {
    const now = await editedFiles().catch(() => null);
    const changed = before && now && !blind ? changedFiles(before, now) : null;
    before = now;
    changed?.forEach((p) => since.add(p));
    if (blind || changed?.length === 0) return;
    forget((changed && touched(since, known)) ?? undefined);
  });
});
const listen = (ask: () => void) => (askers.add(ask), () => void askers.delete(ask));

const openers = new Map<string, () => Promise<Playable>>();
/** The pictures of `key` are of what `open` opens, until the function it returns is called. */
export function stillOf(key: string, open: () => Promise<Playable>) {
  openers.set(key, open);
  return () => void (openers.delete(key), made.delete(`still ${key}`));
}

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

type Shot = { scene: EffectScene; session: number; probe: Probe; /** With the light it is seen in. */ picture: string };
/** Opens the effect, stands the camera where its best moment is seen, and lets `take` use both. */
async function shoot<T>(path: string, take: (s: Shot) => T | Promise<T>): Promise<T | null> {
  const info: Playable = await (openers.get(path) ?? openStill)(path);
  const { session, probe } = info;
  if (session == null) return null;
  try {
    if (!probe?.most_drawn) return null;
    const textures = await Promise.all(info.textures.map((t, i) => (t.error ? null : fetchTexture(session, i, MOST).catch(() => null))));
    const models = await Promise.all(info.models.map((_, i) => fetchParts(session, i).catch(() => null)));
    let { frames } = await fetchFrames(session, probe.best, 1);
    const s = studio();
    s.load(info, textures, models);
    s.aim(probe);
    if (frames[0]) s.aimAt(frames[0]);
    if (info.watches) ({ frames } = await fetchFrames(session, probe.best, 1, s.view()));
    s.show(frames[0] ?? null);
    s.exposure(1);
    let picture = s.picture();
    // A dark one would look empty at this size.
    const light = await brightness(picture);
    if (light < BRIGHT) {
      s.exposure(Math.min(8, (BRIGHT / Math.max(light, 1)) ** 2.2));
      picture = s.picture();
    }
    const got = await take({ scene: s, session, probe, picture });
    s.clear();
    return got;
  } finally {
    void closeEffect(session).catch(() => {});
  }
}

const film = (path: string) =>
  shoot(path, async ({ scene, session, probe }): Promise<Clip | null> => {
    const { ticks, seconds } = clipTicks(probe);
    const c = document.createElement("canvas");
    [c.width, c.height] = [WIDTH * ticks.length, HEIGHT];
    const g = c.getContext("2d")!;
    for (const [i, tick] of ticks.entries()) {
      const { frames } = await fetchFrames(session, tick, 1, scene.view());
      scene.show((frames[0] as Frame) ?? null);
      scene.paint(g, i * WIDTH, 0, WIDTH, HEIGHT);
    }
    const blob = await new Promise<Blob | null>((done) => c.toBlob(done, "image/webp", 0.8));
    return blob && { url: URL.createObjectURL(blob), count: ticks.length, seconds };
  });

/** How many places show each picture now. */
const wanted = new Map<string, number>();
const want = (key: string, by: number) => wanted.set(key, (wanted.get(key) ?? 0) + by);

async function work() {
  if (busy) return;
  busy = true;
  for (let job = queue.shift(); job; job = queue.shift()) {
    const { key, path, kind, done } = job;
    // Nobody looks any more when its turn comes.
    if (!wanted.get(key)) {
      made.delete(key);
      done(null);
      continue;
    }
    const now = roundOf(path);
    const got = await (kind === "still" ? shoot(path, (s) => s.picture) : film(path)).then((g) => (failed.delete(key), g), () => (failed.add(key), null));
    if (got && typeof got === "object") {
      if (now === roundOf(path)) keep(key, got);
      else URL.revokeObjectURL(got.url);
    }
    done(now === roundOf(path) ? got : null);
  }
  busy = false;
}

function keep(key: string, clip: Clip) {
  clips.set(key, clip);
  for (const [old, c] of clips) {
    if (clips.size <= CLIPS) break;
    if (old === key || wanted.get(old)) continue;
    URL.revokeObjectURL(c.url);
    clips.delete(old);
    made.delete(old);
  }
}

/** Lets go of the oldest still pictures nobody looks at. */
function tooMany() {
  const stills = [...made.keys()].filter((k) => k.startsWith("still "));
  for (const key of overLimit(stills, STILLS, (k) => !!wanted.get(k))) {
    made.delete(key);
    failed.delete(key);
  }
}

function picture(path: string, kind: Kind): Promise<Made> {
  const key = `${kind} ${path}`;
  const known = made.get(key);
  if (known) return known;
  const job = new Promise<Made>((done) => {
    const j = { key, path, kind, done };
    // The still ones come first: they are what a list needs.
    const at = kind === "still" ? queue.findIndex((q) => q.kind === "clip") : -1;
    if (at < 0) queue.push(j);
    else queue.splice(at, 0, j);
  });
  made.set(key, job);
  if (kind === "still") tooMany();
  void work();
  return job;
}

/** The still picture of the first of these effects that has one. */
export async function pictureOf(paths: string[]): Promise<string | null> {
  for (const path of paths) {
    want(`still ${path}`, 1);
    const got = await picture(path, "still").finally(() => want(`still ${path}`, -1));
    if (typeof got === "string") return got;
  }
  return null;
}

function usePicture(path: string | null, kind: Kind): Made | undefined {
  const now = useSyncExternalStore(listen, () => roundOf(path));
  const [got, setGot] = useState<{ path: string; round: number; made: Made } | null>(null);
  useEffect(() => {
    if (!path) return;
    let live = true;
    const key = `${kind} ${path}`;
    want(key, 1);
    void picture(path, kind).then((made) => live && now === roundOf(path) && setGot({ path, round: now, made }));
    return () => {
      live = false;
      want(key, -1);
    };
  }, [path, kind, now]);
  // A moving one is gone with its round; a still one stays until the next is made.
  return got && got.path === path && (kind === "still" || got.round === now) ? got.made : undefined;
}

/** The picture of an effect: undefined while it is made, null when there is nothing to see. */
export const useStill = (path: string | null) => usePicture(path, "still") as string | null | undefined;
/** Whether there is no picture because it could not be made. */
export const stillFailed = (path: string | null) => failed.has(`still ${path}`);
/** The same, moving. */
export const useClip = (path: string | null) => usePicture(path, "clip") as Clip | null | undefined;
