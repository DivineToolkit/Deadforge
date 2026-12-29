// One undo history for the whole app: the mod's edits (kept by the backend) and changes on a
// page that are not saved yet (sliders, added physics, colors), in the order they were made.
import { useCallback, useEffect, useRef, useState } from "react";

type Step = { label: string; owner: object; undo: () => void; redo: () => void };
/** null = an edit the backend remembers. */
type Entry = Step | null;

let done: Entry[] = [];
let undone: Entry[] = [];
const LIMIT = 200;

const changed = () => window.dispatchEvent(new Event("df-undo"));
const push = (e: Entry) => {
  done.push(e);
  if (done.length > LIMIT) done.shift();
  undone = [];
  changed();
};

/** A change to the mod's edits was made. */
export const noteEdit = () => push(null);
/** A change on a page that can be taken back. */
export const pushStep = (s: Step) => push(s);
/** Forget the steps of a page (it shows something else now); all of them without an owner. */
export function forgetSteps(owner?: object) {
  const keep = (e: Entry) => owner !== undefined && (e === null || e.owner !== owner);
  done = done.filter(keep);
  undone = undone.filter(keep);
  changed();
}

// Changes to the mod that are being made, and what each is called.
const running = new Map<Promise<unknown>, string>();
/** Undo and redo refuse, and a save waits, until `run` is over. */
export async function asOneStep<T>(run: () => Promise<T>, label = "the last change"): Promise<T> {
  const p = run();
  running.set(p, label);
  try {
    return await p;
  } finally {
    running.delete(p);
  }
}
export const editsRunning = () => running.size > 0;
const allDone = async () => {
  while (running.size) await Promise.allSettled([...running.keys()]);
};
const names = () => [...new Set(running.values())].filter(Boolean).join(", ") || "the last change";

/** What a wait does that takes long: `say` which change it waits for, then `ask` whether to go on without it. */
export type Slow = {
  say: (what: string) => void;
  /** True = go on without it. The question goes away when `done` is over. Throws to give up. */
  ask: (what: string, done: Promise<unknown>) => Promise<boolean>;
  sayAfter?: number;
  askAfter?: number;
};
let hurry: (() => void) | null = null;
/** A wait that is going on asks now. */
export const askNow = () => hurry?.();

/** Waits until every change being made is over, done or failed. False = one is still being made. */
export async function settled(slow?: Slow): Promise<boolean> {
  if (!running.size) return true;
  const done = allDone().then(() => true);
  if (!slow) return done;
  const say = setTimeout(() => slow.say(names()), slow.sayAfter ?? 1000);
  try {
    for (;;) {
      let ask: ReturnType<typeof setTimeout> | undefined;
      const long = new Promise<false>((r) => {
        hurry = () => r(false);
        ask = setTimeout(hurry, slow.askAfter ?? 60_000);
      });
      const over = await Promise.race([done, long]);
      clearTimeout(ask);
      hurry = null;
      if (over) return true;
      clearTimeout(say);
      if (await slow.ask(names(), done)) return !running.size;
      if (!running.size) return true;
    }
  } finally {
    clearTimeout(say);
  }
}
function refuseHalfDone() {
  if (running.size) throw "Wait until the last change is done.";
}

/** The same words as the backend's. */
export const LEFT =
  "This change was not finished when you opened a mod, so it was dropped. Nothing was put into the mod you have open now.";
/** The same with the name of the change. */
export const leftBehind = (label: string) => LEFT.replace("This change", `Your change "${label}"`);
let mod = 0;
let opening: Promise<unknown> = Promise.resolve();
/** Runs `open`, which opens another mod. */
export async function openingMod<T>(open: () => Promise<T>): Promise<T> {
  const p = open().then((r) => (mod++, r));
  const before = opening;
  opening = Promise.all([before, p.catch(() => {})]);
  return p;
}
/** Remembers the open mod. What it returns throws once another one is open. */
export function onMod(): () => Promise<void> {
  const of = mod;
  return async () => {
    await opening;
    if (mod !== of) throw LEFT;
  };
}

// Undo and redo steps run one at a time, in the order they were asked for.
let stepping: Promise<unknown> = Promise.resolve();
function inTurn<T>(run: () => Promise<T>): Promise<T> {
  const p = stepping.then(run);
  stepping = p.catch(() => {});
  return p;
}
/** Waits until every undo and redo asked for is over. */
export async function stepsOver(): Promise<void> {
  for (let last; last !== stepping; ) {
    last = stepping;
    await last;
  }
}

export type Backend = { undo: () => Promise<string | null>; redo: () => Promise<string | null> };

export async function undoStep(b: Backend): Promise<string | null> {
  refuseHalfDone();
  return inTurn(() => undoNow(b));
}
async function undoNow(b: Backend): Promise<string | null> {
  const e = done.pop();
  // Edits made before this list began (a reload) are still known to the backend.
  if (e === undefined || e === null) {
    const l = await b.undo();
    if (l) undone.push(null);
    changed();
    return l;
  }
  e.undo();
  undone.push(e);
  changed();
  return e.label;
}
export async function redoStep(b: Backend): Promise<string | null> {
  refuseHalfDone();
  return inTurn(() => redoNow(b));
}
async function redoNow(b: Backend): Promise<string | null> {
  const e = undone.pop();
  if (e === undefined) return null;
  if (e === null) {
    const l = await b.redo();
    if (l) done.push(null);
    changed();
    return l;
  }
  e.redo();
  done.push(e);
  changed();
  return e.label;
}
/** What the next undo and redo are: a page step's name, "edit", or null. */
export const peek = () => {
  const name = (e: Entry | undefined) => (e === undefined ? null : e === null ? "edit" : e.label);
  return { undo: name(done[done.length - 1]), redo: name(undone[undone.length - 1]) };
};
export function useUndoPeek() {
  const [p, setP] = useState(peek);
  useEffect(() => {
    const f = () => setP(peek());
    window.addEventListener("df-undo", f);
    return () => window.removeEventListener("df-undo", f);
  }, []);
  return p;
}

/**
 * State whose changes can be undone. Changes close together (dragging a slider) are one step.
 * The third value sets it without a step and forgets its history (something else was opened).
 */
export function useUndoable<T>(first: T | (() => T), label: string): [T, (v: T | ((cur: T) => T)) => void, (v: T) => void] {
  const [value, setValue] = useState<T>(first);
  const now = useRef(value);
  const me = useRef({}).current;
  const last = useRef({ at: 0, step: null as { to: T } | null });
  const put = useCallback((v: T) => {
    now.current = v;
    setValue(v);
  }, []);
  const set = useCallback(
    (v: T | ((cur: T) => T)) => {
      const from = now.current;
      const to = typeof v === "function" ? (v as (cur: T) => T)(from) : v;
      if (Object.is(from, to) || JSON.stringify(from) === JSON.stringify(to)) return;
      const t = Date.now();
      const top = done[done.length - 1];
      if (last.current.step && t - last.current.at < 600 && top && top.owner === me) {
        last.current.step.to = to;
      } else {
        const step = { to };
        last.current.step = step;
        pushStep({
          label,
          owner: me,
          undo: () => {
            last.current.step = null;
            put(from);
          },
          redo: () => {
            last.current.step = null;
            put(step.to);
          },
        });
      }
      last.current.at = t;
      put(to);
    },
    [label, me, put],
  );
  const reset = useCallback(
    (v: T) => {
      last.current.step = null;
      forgetSteps(me);
      put(v);
    },
    [me, put],
  );
  return [value, set, reset];
}
