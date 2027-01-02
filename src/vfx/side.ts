// One picture of the recolor preview: an effect in some colours, simulated and drawn as on the Effects page.
import { GLTFLoader } from "three/examples/jsm/loaders/GLTFLoader.js";
import { changeEffect, closeEffect, fetchFrames, fetchModel, fetchParts, fetchTexture } from "../effects/api";
import { enter, momentOf } from "../effects/change";
import type { JointInfo, Probe } from "../effects/info";
import type { Frame, PiecePacket, TexturePacket } from "../effects/packet";
import { Player } from "../effects/player";
import { EffectScene, type Backdrop } from "../effects/scene";
import { openColored } from "./open";
import { drawnAlike, textureKey, type Colors, type Plan } from "./plan";

/** Textures need no more pixels than this in a picture of this size. */
const MOST = 1024;
const frame = () => new Promise(requestAnimationFrame);

type Shown = { plan: Plan; info: JointInfo; textures: (TexturePacket | null)[]; models: (PiecePacket[] | null)[]; /** Nothing was drawn since the plan was opened. */ empty: boolean };

export class Side {
  readonly scene: EffectScene;
  player: Player | null = null;
  private shown: Shown | null = null;
  private files = new Map<string, TexturePacket | null>();
  /** Raised by everything that makes what is on its way useless. */
  private turn = 0;

  constructor(host: HTMLElement) {
    this.scene = new EffectScene(host);
  }

  get probe(): Probe | null {
    return this.shown?.info.probe ?? null;
  }

  /** Shows the effect in these colours: from its start, or for the same plan at the moment `lead` shows. Null when
   *  something else was asked for meanwhile. The files in `keep` stay as they were. */
  async open(plan: Plan, colors: Colors, lead: () => Player | null, keep: ReadonlySet<string> = new Set()): Promise<JointInfo | null> {
    const old = this.shown?.plan === plan ? this.shown : null;
    if (!old) this.empty();
    const mine = ++this.turn;
    const live = () => mine === this.turn;
    const info = await openColored(keep.size ? { ...plan, files: plan.files.filter((f) => !keep.has(f)) } : plan, colors);
    const { session } = info;
    if (session == null) return live() ? info : null;
    try {
      const { textures, models } = await this.load(session, info, old);
      if (!live()) return this.drop(session);
      const next = { plan, info, textures, models, empty: (old?.empty ?? true) && !info.probe?.most_drawn };
      let camera = this.scene.view();
      const p = new Player((from, count, again) => {
        if (!again) camera = this.scene.view();
        return fetchFrames(session, from, count, camera);
      });
      const stage = {
        load: () => void ((old && drawnAlike(old, next)) || this.scene.load(info, textures, models)),
        show: this.scene.show.bind(this.scene),
        aim: this.scene.aim.bind(this.scene),
      };
      const from = old && (lead() ?? this.player);
      await enter(stage, p, info.probe, from && old && momentOf(from, old.info.probe, old), (was) => changeEffect(session, { seeded: false, shown: was.shown }), frame, live);
      if (!live()) return this.drop(session);
      this.close();
      [this.shown, this.player] = [next, p];
      if (!old) void this.stand(plan, info);
      return info;
    } catch (e) {
      this.drop(session);
      if (live()) throw e;
      return null;
    }
  }

  private async load(session: number, info: JointInfo, old: Shown | null) {
    if (!old) this.files.clear();
    const textures = await Promise.all(
      info.textures.map(async (t, i) => {
        if (t.error) return null;
        const key = textureKey(t, i);
        const known = key && this.files.get(key);
        if (known) return known;
        const made = await fetchTexture(session, i, MOST).catch(() => null);
        if (key) this.files.set(key, made);
        return made;
      }),
    );
    const same = old && old.info.models.join() === info.models.join();
    const models = same ? old.models : await Promise.all(info.models.map((_, i) => fetchParts(session, i).catch(() => null)));
    return { textures, models };
  }

  /** Whom the effect plays on, as a shadow. */
  private async stand(plan: Plan, { on_hero, hero }: JointInfo) {
    if (!on_hero || !hero || hero.fault) return;
    // Without the hero the effect is still seen.
    const g = await fetchModel(hero.model).then((glb) => new GLTFLoader().parseAsync(glb, "")).catch(() => null);
    if (g && this.shown?.plan === plan) this.scene.stands(g.scene);
  }

  /** The frame that shows the most of it. */
  private best: Frame | null = null;
  /** The background it is seen best on. */
  async ground(): Promise<Backdrop> {
    const { session, probe } = this.shown?.info ?? {};
    this.best = null;
    if (session == null || !probe?.most_drawn) return "dark";
    const { frames } = await fetchFrames(session, probe.best, 1);
    if (!frames[0] || this.shown?.info.session !== session) return "dark";
    this.best = frames[0];
    return this.scene.clearest(frames[0]);
  }

  /** Stands where the effect fills the picture, which may be narrow; a little back, for it moves. */
  face() {
    if (!this.best || !this.scene.aimAt(this.best, 1.2 * Math.max(1, 1 / this.scene.aspect))) this.scene.aim(this.probe);
  }

  private drop(session: number) {
    void closeEffect(session).catch(() => {});
    return null;
  }

  private close() {
    if (this.shown?.info.session != null) this.drop(this.shown.info.session);
    this.shown = this.player = null;
  }

  empty() {
    this.turn++;
    this.close();
    this.scene.stands(null);
    this.scene.clear();
  }

  dispose() {
    this.empty();
    this.scene.dispose();
  }
}
