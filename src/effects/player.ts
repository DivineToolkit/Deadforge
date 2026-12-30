// Plays frames the backend simulates: asks for them ahead of time and shows them on the page's own clock.
import type { Changed } from "./api";
import type { Frame, FramePacket } from "./packet";

/** `again`: with the same camera as the last time, which the backend then takes. */
export type Fetch = (from: number, count: number, again: boolean) => Promise<FramePacket>;

/** Seconds an ended effect stays empty before it starts over. */
const REST = 0.5;
/** Replies without a frame until that is a fault. */
const TRIES = 20;
/** Requests open at the same time. */
const OPEN = 2;
/** Seconds the time slider reaches past what was played, when nobody knows the end. */
const ROOM = 10;
/** Where that slider ends, after `reached` seconds were played. It stands still while it is `held`. */
export const sliderEnd = (reached: number, over = Infinity, held: number | null = null) => (over < Infinity ? over : (held ?? (Math.floor(reached / ROOM) + 1) * ROOM));
/** Seconds of frames kept ready. */
const AHEAD = 0.12;

export class Player {
  /** Frames the effect is simulated at, a second. */
  rate = 60;
  /** Shown seconds per second; the simulation's own steps stay as they are. */
  speed = 1;
  playing = true;
  /** Starts over by itself once it has ended; else it stops there. */
  loop = true;
  frame: Frame | null = null;
  /** The last second went by without enough frames. */
  slow = false;
  fault: string | null = null;
  /** The camera moved, and playing up to this moment again costs too much: what is shown goes by where it was. */
  stale = false;
  /** The latest second shown since the last change. */
  reached = 0;
  /** The second it was found to end at since the last change. */
  over = Infinity;

  private at = 0;
  /** The frame `advance` last told of. */
  private told: Frame | null = null;
  /** The frame the clock starts from is not shown yet. */
  private fresh = true;
  private rest = 0;
  private ready = new Map<number, Frame>();
  private next = 0;
  private open = 0;
  /** Replies without a frame since the last jump. */
  private empty = 0;
  private end = Infinity;
  /** Raised by everything that makes frames on their way useless. */
  private turn = 0;
  private wanted = 0;
  private got = 0;

  private fetch: Fetch;
  /** The number the frames that count carry. */
  generation = 0;

  constructor(fetch: Fetch) {
    this.fetch = fetch;
  }

  /** The moment asked for last is not shown yet. */
  get waits() {
    return this.fresh && !this.fault;
  }

  /** It has ended, and nothing starts it over. */
  get ended() {
    return !this.loop && !this.fresh && !!this.frame?.finished;
  }

  get tick() {
    return Math.floor(this.at);
  }

  /** Shows `tick` next. The last frame stays until that one arrives. */
  seek(tick: number) {
    this.turn++;
    this.at = this.next = Math.max(0, Math.round(tick));
    this.ready.clear();
    this.open = this.rest = this.empty = 0;
    this.end = Infinity;
    this.fresh = true;
    this.fault = null;
    // From the start all goes by the camera of now.
    if (!this.at) this.stale = false;
    this.fill();
  }

  /** From the start. One that has ended plays, also after it stopped there. */
  restart() {
    if (this.ended) this.playing = true;
    this.seek(0);
  }

  /** The backend changed the effect: older frames no longer count. A late reply to an earlier change does nothing. */
  changed(generation: number, tick: number) {
    if (generation < this.generation) return;
    this.generation = generation;
    this.reached = 0;
    this.over = Infinity;
    this.stale = false;
    this.seek(tick);
  }

  /** The effect is another one now. One that could not catch up plays from its start, also when it was paused. */
  again(to: Changed) {
    this.changed(to.generation, to.tick);
    if (!to.caught_up) this.playing = true;
  }

  /** The seconds into the effect that are shown. */
  get shown() {
    return this.tick / this.rate;
  }

  /** Waits for the first frame; false when none comes. */
  async first(frame: () => Promise<unknown>): Promise<boolean> {
    while (this.waits && !this.advance(0)) await frame();
    return !this.fault;
  }

  step(by: number) {
    this.playing = false;
    const to = Math.max(0, this.tick + by);
    if (this.ready.has(to)) {
      this.at = to;
      this.show();
    } else this.seek(to);
  }

  /** Asks for the frame shown once more, for another camera. What is there stays when the backend gives none. */
  refresh() {
    if (this.waits || this.open) return;
    const [from, turn, count] = [this.tick, this.turn, this.ahead];
    this.open++;
    this.fetch(from, count, false).then(
      (p) => {
        if (turn !== this.turn) return;
        if (!p.frames.length) {
          this.open--;
          this.stale = p.stale;
        } else {
          this.ready.clear();
          this.end = Infinity;
          this.next = from + count;
          this.arrived(p, turn, from, from + count - 1);
        }
      },
      (e) => this.failed(e, turn),
    );
  }

  private failed(e: unknown, turn: number) {
    if (turn === this.turn) this.fault = String(e instanceof Error ? e.message : e);
  }

  private get ahead() {
    return Math.min(32, Math.max(6, Math.ceil(this.rate * this.speed * AHEAD)));
  }

  /** Moves the clock on; true when `frame` is another one than at the last call. */
  advance(seconds: number): boolean {
    if (!this.fault) this.move(seconds);
    const other = this.frame !== this.told;
    this.told = this.frame;
    return other;
  }

  private move(seconds: number) {
    const want = seconds * this.rate * this.speed;
    if (!this.show()) {
      this.fill();
      // The first frame after a jump may take a moment.
      if (this.playing && !this.fresh) this.measure(want, 0);
      return;
    }
    if (this.fresh) {
      this.fresh = false;
      this.empty = 0;
    } else if (this.playing) {
      if (this.ended) this.playing = false;
      if (this.frame?.finished) {
        this.rest += seconds;
        if (this.loop && this.rest >= REST) this.seek(0);
        return;
      }
      const last = Math.min(this.next - 1, this.end);
      // Never past what is simulated: steps are not skipped.
      const go = Math.min(want, Math.max(0, last + 0.999 - this.at));
      this.at += go;
      this.measure(want, last === this.end ? want : go);
      this.show();
    }
    this.fill();
  }

  private show(): boolean {
    const f = this.ready.get(this.tick);
    if (!f) return false;
    this.frame = f;
    this.reached = Math.max(this.reached, f.tick / this.rate);
    for (const t of this.ready.keys()) if (t < this.tick) this.ready.delete(t);
    return true;
  }

  private measure(want: number, got: number) {
    this.wanted += want;
    this.got += got;
    if (this.wanted < this.rate * this.speed) return;
    this.slow = this.got < this.wanted * 0.9;
    this.wanted = this.got = 0;
  }

  private fill() {
    const ahead = this.ahead;
    while (this.open < OPEN && this.next <= this.end && this.next < this.tick + ahead) {
      const [from, turn, count] = [this.next, this.turn, Math.ceil(ahead / OPEN)];
      this.next += count;
      this.open++;
      this.fetch(from, count, this.empty > 0).then(
        (p) => this.arrived(p, turn, from, from + count - 1),
        (e) => this.failed(e, turn),
      );
    }
  }

  private arrived(p: FramePacket, turn: number, from: number, to: number) {
    if (turn !== this.turn) return;
    this.open--;
    if (p.generation !== this.generation) return;
    this.stale = p.stale;
    if (!p.frames.length) {
      // Asked again, it goes by what was played before.
      if (this.empty++ >= TRIES) this.fault = "The simulation gave no frames.";
      this.next = Math.min(this.next, from);
      return;
    }
    for (const f of p.frames) {
      this.ready.set(f.tick, f);
      if (!f.finished) continue;
      this.end = Math.min(this.end, f.tick);
      this.over = Math.min(this.over, f.tick / this.rate);
    }
    // A reply may hold fewer frames than asked for: ask for the rest again.
    const last = p.frames[p.frames.length - 1].tick;
    if (last < to && last < this.end) this.next = Math.min(this.next, last + 1);
  }
}
