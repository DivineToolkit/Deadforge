// How alike the game every effect plays here: found by playing the first seconds of each, once somebody asks.
import type { JointInfo, Verdict } from "./info";
import { verdict } from "./remarks.ts";
import type { Known, Plays } from "./tree";

export type Grade = Extract<Verdict, "exact" | "close" | "not" | "sound" | "unused"> | "shut";
export const GRADES: Record<Grade, string> = {
  exact: "Exact",
  close: "Close to the game",
  not: "Differs from the game",
  sound: "Only a sound",
  unused: "Not started by the game",
  shut: "Does not open here",
};

/** Effects asked for at once. */
const EACH = 48;
/** Those that may be exact come first. */
const FIRST: Plays[] = ["alike", "fully", "partly", "nothing"];
type Asked = { path: string; homes: string[] };
/** Asking again stops the one before; for none, it only stops. */
type Look = (all: Asked[]) => Promise<(JointInfo | null)[]>;
type Want = { paths: string[]; known: Map<string, Known>; homes: (path: string) => string[] };

/** What an edit of the files `changed` can change: them, all that starts them, and all that those start. */
export function touched(changed: Iterable<string>, known: Map<string, Known>): Set<string> {
  const above = new Set(changed);
  // A set also goes over what is added meanwhile.
  for (const p of above) known.get(p)?.parents.forEach((q) => above.add(q));
  const children = new Map<string, string[]>();
  for (const [p, k] of known) for (const q of k.parents) children.set(q, [...(children.get(q) ?? []), p]);
  for (const p of above) children.get(p)?.forEach((q) => above.add(q));
  return above;
}

export class Grades {
  /** Another map with each step. */
  of: ReadonlyMap<string, Grade> = new Map();
  isRunning = false;
  fault: string | null = null;
  private turn = 0;
  private tell = new Set<() => void>();
  private look: Look;
  private want: Want | null = null;
  /** What is left has to be found anew. */
  private isStale = false;
  /** Changed since the batch that is out was asked for. */
  private changed = new Set<string>();
  private going: Promise<void> = Promise.resolve();
  private left: string[] = [];
  constructor(look: Look) {
    this.look = look;
  }

  /** Changes with each step. */
  step = 0;
  subscribe = (f: () => void) => {
    this.tell.add(f);
    return () => void this.tell.delete(f);
  };
  private say() {
    this.step++;
    this.tell.forEach((f) => f());
  }

  /** Goes on with those of `paths` that have none yet. One that runs takes them over. */
  run(paths: string[], known: Map<string, Known>, homes: (path: string) => string[]): Promise<void> {
    this.want = { paths, known, homes };
    this.isStale = true;
    if (!this.isRunning) this.going = this.go(this.want, ++this.turn);
    return this.going;
  }
  private async go(want: Want, mine: number) {
    [this.isRunning, this.fault] = [true, null];
    this.say();
    try {
      for (;;) {
        want = this.want ?? want;
        if (this.isStale) {
          const at = (p: string) => FIRST.indexOf(want.known.get(p)?.plays ?? "nothing");
          this.left = want.paths.filter((p) => !this.of.has(p)).sort((a, b) => at(a) - at(b));
          this.isStale = false;
        }
        const some = this.left.splice(0, EACH);
        if (!some.length) break;
        this.changed.clear();
        const infos = await this.look(some.map((path) => ({ path, homes: want.homes(path) })));
        if (mine !== this.turn) return;
        const of = new Map(this.of);
        some.forEach((p, k) => this.changed.has(p) || of.set(p, infos[k] ? (verdict(infos[k], false) as Grade) : "shut"));
        this.of = of;
        this.say();
      }
    } catch (e) {
      if (mine !== this.turn) return;
      this.fault = String(e);
    }
    this.isRunning = false;
    this.say();
  }
  stop() {
    if (this.isRunning) void this.look([]).catch(() => {});
    this.turn++;
    this.isRunning = false;
    this.say();
  }
  /** Those of `paths` may be graded otherwise now, and one that runs grades them again; all without it, and it stops. */
  forget(paths?: Set<string>) {
    this.of = paths ? new Map([...this.of].filter(([p]) => !paths.has(p))) : new Map();
    if (!paths) return this.stop();
    paths.forEach((p) => this.changed.add(p));
    this.isStale = true;
    this.say();
  }
}

/** How many of `paths` have each grade. */
export function countGrades(paths: string[], of: ReadonlyMap<string, Grade>): Record<Grade, number> & { all: number } {
  const n = { all: 0, exact: 0, close: 0, not: 0, sound: 0, unused: 0, shut: 0 };
  for (const p of paths) {
    const g = of.get(p);
    if (g) n[g]++, n.all++;
  }
  return n;
}
