// What differs from the game, in the words of somebody who makes a mod: how much it changes the look and what to do.
import { plainName } from "./classes.ts";
import { isLayer, isSpeck, onlySound, soundText, standText } from "./info.ts";
import type { EffectInfo, JointInfo, PartState, Playable, PointUse, Verdict } from "./info.ts";

/** `same`: it should look right. `light`: brightness, colour or fine shading. `maybe`: it depends on the ability or the model.
 *  `differs`: something looks or moves otherwise. */
export type Look = "same" | "light" | "maybe" | "differs";
export type Remark = {
  look: Look;
  text: string;
  /** What to do about it. */
  todo?: string;
  /** What the engine or the preview does, for those who want to know. */
  detail: string[];
};

const ORDER: Look[] = ["differs", "maybe", "light", "same"];
export const LOOK: Record<Look, string> = { differs: "You will see a difference", maybe: "Can look different in the game", light: "Only the light or shading", same: "Should look the same" };

const IN_GAME = "Try it in the game before you rely on this part.";
const PLACE = "Set them under Control points on the right.";

const OUTLINE = /its outline is read|its solid outline is read|outline is left out while/;

const ORDER_TEXT = "Only the order in which its layers lie over each other was measured with another version of the game, so some may be in another order.";
/** What fits when the rules were checked with the game as it is now. */
const ORDER_NOW = "Only the order in which its layers lie over each other was measured with an earlier version of the game, so some may be in another order. The rules for everything else were checked with this version.";

const GUESS_TEXT = "Some of its layers may lie over each other in another order than in the game.";
/** Both at once: the one sentence says what the other does. */
function oneOrder(all: Remark[]): Remark[] {
  const guess = all.find((r) => r.text === GUESS_TEXT);
  const measured = all.find((r) => r.text === ORDER_TEXT || r.text === ORDER_NOW);
  if (!guess || !measured) return all;
  const text = `${GUESS_TEXT.slice(0, -1)}: for some it is a guess, and the rest was measured with ${measured.text === ORDER_NOW ? "an earlier" : "another"} version of the game.`;
  return all.flatMap((r) => (r === measured ? [] : r === guess ? { ...guess, text, detail: [...new Set([...guess.detail, ...measured.detail])] } : r));
}

type Rule = [RegExp, Look, string, string?];
/** The first that fits a reason of the backend counts. */
export const RULES: Rule[] = [
  [/lights the floor|light on it is only|how brightly that is lit|falls on its relief|light gets weaker|light that is a line|light of a line falls|shadows are not/, "light", "Its light and shading are a little brighter or darker here than in the game."],
  [/sheen is not|soft edges where it touches/, "light", "A fine shine or soft edge is missing."],
  [/For some it is a guess/, "differs", GUESS_TEXT, IN_GAME],
  [/in another build of the game/, "differs", ORDER_TEXT, IN_GAME],
  [/last part of the number they are sorted by/, "same", "Which layer lies on top follows the game's own rules, but part of that was not checked in the game."],
  [/lies over the others is worked out|does not sort its sprites|changes only what is under|takes its turn among the others|lie before or behind it as sprites do|very same place/, "same", "Which layer lies on top follows the game's own rules, but was not compared with the game for this effect."],
  [/outline is left out while/, "maybe", "Its outline is left out here. The game may draw one."],
  [/its solid outline is read/, "maybe", "Its outline was not compared with the game, and its color can be wrong."],
  [/it goes by the camera/, "maybe", "It changes with where you look from. In the game a player looks from somewhere else."],
  [/here nothing hides that point/, "maybe", "In the game part of it gets weaker when something hides the point it watches. Here that point is always seen."],
  [/the wind of a map is not here/, "maybe", "Wind on a map can push its particles. There is none here."],
  [/the air in the map's fog/, "maybe", "In the fog of a map its light also brightens the air. There is no fog here."],
  [/only where something solid/, "maybe", "It shows only behind something solid, such as a wall or a hero. Where nothing stands in front of it here, you do not see it."],
  [/the light style by which it flickers could/, "light", "Its light flickers in the game. Here it shines evenly."],
  [/moves its pictures or holds light/, "differs", "Its pictures change less smoothly here than in the game, or lack some of their light."],
  [/texture of motion moves/, "maybe", "How its pictures move into each other was not compared with the game."],
  [OUTLINE, "maybe", "Its outline was not compared with the game."],
  [/texture of details is read|surface shakes is read/, "maybe", "Its fine surface pattern or its shaking was not compared with the game."],
  [/put in order by the box/, "maybe", "Where its model is seen through, another layer may lie on top once the model moves."],
  [/only darken/, "light", "The game can darken it at times. That is left out here, as it is not known when and how much."],
  [/only some of its pixels are drawn/, "light", "Where it is half clear, its fine grain has another pattern than in the game."],
  [/bends nothing where|only adds shows nothing|how much it then hides|all of its map of normals|seen only as a glow|which frame of its animation/, "same", "Fine details of how it is drawn were not compared with the game for this effect."],
  [/random numbers of the game's own/, "same", "The game rolls some of it anew each time, so no two casts look alike."],
  [/past the last corner of the bolt/, "maybe", "Particles past the end of its lightning can be anywhere in the game, and elsewhere each time.", IN_GAME],
  [/plays a sound at its particles/, "same", "It plays a sound in the game, which is not heard here."],
  [/bodies of its physics/, "maybe", "The game can hand its particles to its physics. What that shows is left out here.", IN_GAME],
  [/hitboxes/, "maybe", "Its particles move along with the model here. On a model without hitboxes the game can leave some of them behind."],
  [/look of the hero under it/, "differs", "In the game it changes how the hero under it looks. That is left out here.", IN_GAME],
  [/the game shakes the camera/, "differs", "It shakes the screen in the game. Here the picture stands still.", IN_GAME],
  [/liquid its particles melt/, "differs", "Its liquid is left out here, so the game shows more than you see.", IN_GAME],
  [/animation does not play|as it was built, not as it moves|moves only its bones|surface does not shake/, "differs", "Its model does not move or change as it does in the game.", IN_GAME],
  [/stays behind: it is the hero|drawn as the hero, and none/, "differs", "Part of it needs a hero, and nobody stands here.", "Pick a hero on the right."],
  [/ is not drawn: |names no material|cannot be read|that model/, "differs", "A texture, material or model it needs could not be read, so part of it is invisible.", "Check that the file is in the game or in your mod."],
  [/can cloak it|give it another color/, "maybe", "The game can cloak or recolor its model while something works on the hero. Here it keeps its own look."],
  [/keeps its own material always wears/, "maybe", "Part of its model may change its look in the game. Here it keeps the first one.", IN_GAME],
  [/outline is not drawn|texture of details is not drawn|does not bend what|first skin|all of it is drawn at once|only the first \d+ of its/, "differs", "Part of its surface is drawn more simply than in the game.", IN_GAME],
  [/how long the pictures of a texture play/, "differs", "Its particles may live longer or shorter than in the game.", IN_GAME],
];
type Said = [Look, string, string?];
const REST: Record<Exclude<PartState, "exact" | "off">, Said> = {
  missing: ["differs", "Part of it is left out here, so the game shows more than you see.", IN_GAME],
  about: ["differs", "Some of its settings have no effect here.", IN_GAME],
  unsure: ["same", "Some of its rules were read from the game but not compared with it."],
};

type Lowered = { class: string; state: PartState; reason: string; parts: number };

const same = (r: Remark) => r.look + r.text;
/** Each text once with all its details, what is seen most first. */
function joined(all: Remark[]): Remark[] {
  const out = new Map<string, Remark>();
  for (const r of all) {
    const old = out.get(same(r));
    if (old) old.detail.push(...r.detail.filter((d) => !old.detail.includes(d)));
    else out.set(same(r), { ...r, detail: [...new Set(r.detail)] });
  }
  return [...out.values()].sort((a, b) => ORDER.indexOf(a.look) - ORDER.indexOf(b.look));
}

function said(reason: string, state: PartState, by = ""): Remark {
  const rule = RULES.find(([r]) => r.test(reason));
  const [look, text, todo] = rule ? (rule.slice(1) as Said) : state === "missing" || state === "about" ? REST[state] : REST.unsure;
  return { look, text, ...(todo && { todo }), detail: [by + reason] };
}

const ofParts = (all: Lowered[]) => all.map((l) => said(l.reason, l.state, `${plainName(l.class)}${l.parts > 1 ? ` (${l.parts} parts)` : ""}: `));

export const pointNames = (p: PointUse[]) => `control point${p.length > 1 ? "s" : ""} ${words(p.map((u) => String(u.point)))}`;

function ofPoints(points: PointUse[], unstarted: boolean): Remark[] {
  const part = points.filter((p) => p.code && !p.code.enough && p.from !== "open" && p.from !== "child");
  const of = (...from: PointUse["from"][]) => points.filter((p) => from.includes(p.from) && !part.includes(p));
  const [filed, coded, open] = [of("file"), of("code"), of("open", "child")];
  const out: Remark[] = [];
  if (unstarted && open.length) out.push({ look: "maybe", text: "It reads places or sizes that nothing sets, as far as was found.", todo: PLACE, detail: [
    `Nothing was found that sets ${pointNames(open)}, so ${open.length > 1 ? "they stand" : "it stands"} at 0 until you change that.`,
  ] });
  else if (open.length + part.length) out.push({ look: "differs", text: "The game gives this effect places or sizes that are not known here, so its position, length or size can be wrong.", todo: PLACE, detail: [
    open.length && `The game sets ${pointNames(open)}. Here ${open.length > 1 ? "they stand" : "it stands"} at 0 until you change that.`,
    part.length && `The game sets ${pointNames(part)}, and not all of what it puts there is known here.`,
  ].filter((d) => typeof d === "string") });
  const chosen = coded.filter((p) => p.code?.chosen);
  const [read, likely] = [coded.filter((p) => p.code?.sure && !p.code.chosen), coded.filter((p) => !p.code?.sure && !p.code?.chosen)];
  const unset = (all: PointUse[]) => all.filter((p) => p.code && !p.code.what), set = (all: PointUse[]) => all.filter((p) => !p.code || p.code.what);
  const stay = (all: PointUse[]) => `sets ${pointNames(all)}, so ${all.length > 1 ? "they stay" : "it stays"} at 0.`;
  if (chosen.length) out.push({ look: "maybe", text: "Some of its places or sizes change in play. The preview picked one case, and that is what you see.", todo: PLACE, detail: [
    `In play ${pointNames(chosen)} change${chosen.length > 1 ? "" : "s"}. Here you see one case; move ${chosen.length > 1 ? "them" : "it"} on the right to see others.`,
  ] });
  if (likely.length) out.push({ look: "maybe", text: "Some of its places or sizes are worked out, not read from the game, and can be wrong.", todo: PLACE, detail: [
    set(likely).length && `What the game puts in ${pointNames(set(likely))} is worked out from what the game does for this kind of use.`,
    unset(likely).length && `No code that was found ${stay(unset(likely))}`,
  ].filter((d) => typeof d === "string") });
  if (read.length) out.push({ look: "same", text: "Its places and sizes are those that the game gives it.", detail: [
    set(read).length && `The game sets ${pointNames(set(read))}.`,
    unset(read).length && `Nothing in the game's code ${stay(unset(read))}`,
  ].filter((d) => typeof d === "string") });
  if (filed.length) out.push({ look: "maybe", text: "It plays as its file says. The game can move it or change its size.", detail: [`Its file sets ${pointNames(filed)}.`] });
  return out;
}

/** Why sprites are left out. */
export const brokenText = (hasPoints: boolean) =>
  `Some particles are left out: their color or direction cannot be worked out here.${hasPoints ? " That happens when a control point stands at zero: give it another place on the right." : ""}`;

const SPECK: Remark = { look: "maybe", text: "It is only a speck from where the game shows it, so its look cannot be judged here.", todo: IN_GAME, detail: ["The game fades it or cuts it off close up."] };

function ofTable({ table, session }: Playable): Remark[] {
  const out: Remark[] = [];
  const why = table.why ? [table.why] : [];
  if (table.state === "missing") out.push(session == null
    ? { look: "differs", text: "It does not play: the game's list of random numbers was not found.", todo: "Check in Settings that the game is found, or play it with other numbers below.", detail: why }
    : { look: "differs", text: "It plays with other random numbers than the game's, so sizes, places and times differ.", todo: "Check in Settings that the game is found.", detail: why });
  if (table.state === "new_build") out.push({ look: "same", text: "Your game is not the version that the preview was checked with.", todo: "If something looks odd, compare it in the game.", detail: ["Its random numbers were found, but the rules were checked with another version.", ...why] });
  return out;
}

function shared(info: Playable): Remark[] {
  const { probe } = info;
  const out = [...(isSpeck(info) ? [SPECK] : []), ...ofPoints(info.points, info.unstarted)];
  if (probe?.lit) out.push({ look: "light", text: "The map lights it in the game, so it gets brighter, darker or tinted from place to place.", todo: "Click the moon under the picture to see it in dim and in white light.", detail: ["Here one light falls on it from all sides: a dim blue as at one place of a map at night, or white."] });
  if (probe?.broken) out.push({ look: "differs", text: brokenText(info.points.length > 0), detail: ["By the game's own rule a value that is no number is not drawn."] });
  return out;
}

const STOOD = /this one stands in/;
const IDLE = /hero stands idle/;
const POSED = /in the pose the author of the effect looked at it in \((.+)\);/;

const ofSystem = (all: string[]) => all.filter((s) => !HERO.test(s)).map((s) => said(s, "about"));

/** What is said of the hero, in as few sentences as that takes. */
function ofHero(all: string[]): Remark[] {
  const [stood, idle] = [STOOD, IDLE].map((r) => all.find((s) => r.test(s)));
  const posed = all.find((s) => POSED.test(s));
  if (stood && posed) return [{ look: "maybe", text: "Nobody chose a hero, so this one was picked for you, in the pose that the author of the effect used. The game was not seen to use that pose, and there the effect moves with the hero.", todo: "Pick another hero on the right.", detail: [stood, posed] }, ...all.filter((s) => HERO.test(s) && s !== stood && s !== posed).map(oneOfHero)];
  if (!stood || !idle) return all.filter((s) => HERO.test(s)).map(oneOfHero);
  const text = "Nobody chose a hero, so this one was picked for you and stands idle. In the game the effect moves with the hero, and on another it can sit or look otherwise.";
  const rest = all.filter((s) => HERO.test(s) && s !== stood && s !== idle);
  return [{ look: "maybe", text, todo: "Pick another hero on the right.", detail: [stood, idle] }, ...rest.map(oneOfHero)];
}

const HERO = /none is chosen|a hero stands in for that|leaves particles behind|this one stands in|hero stands idle|hero stands still|in the pose the author/;
function oneOfHero(s: string): Remark {
  if (/none is chosen/.test(s)) return { look: "differs", text: "It plays on a hero, and nobody stands here.", todo: "Pick a hero on the right.", detail: [s] };
  if (/a hero stands in for that/.test(s)) return { look: "differs", text: "In the game this plays on a creature, a thing or a part of the map, not on a hero.", todo: IN_GAME, detail: [s] };
  if (/leaves particles behind/.test(s)) return { look: "differs", text: "The hero stays in one place here. In the game its particles are drawn out behind the hero.", todo: IN_GAME, detail: [s] };
  if (STOOD.test(s)) return { look: "maybe", text: "It plays on a hero, and this one was picked for you. On another it can sit or look otherwise.", todo: "Pick another hero on the right.", detail: [s] };
  if (POSED.test(s)) return { look: "maybe", text: "The hero is in the pose that the author of the effect used, over and over. The game was not seen to use that pose, and there the effect also moves with the hero's steps and casts.", detail: [s] };
  if (IDLE.test(s)) return { look: "maybe", text: "The hero stands idle here. In the game the effect also moves with the hero's steps and casts.", detail: [s] };
  return { look: "differs", text: "The hero stands still here. In the game the effect moves with the hero.", todo: IN_GAME, detail: [s] };
}

/** Everything that differs from the game, what is seen most first. */
export function remarks(info: EffectInfo | JointInfo): Remark[] {
  if ("members" in info) {
    const gone = info.missing.map((p) => p.split("/").pop()!);
    const lost: Remark[] = gone.length ? [{ look: "differs", text: "It starts effects whose files are not there, so part of it is missing.", todo: "In the game they are missing too, unless your mod brings them.", detail: [`Not found: ${words(gone)}.`] }] : [];
    return oneOrder(joined([...lost, ...ofTable(info), ...ofHero(info.system), ...shared(info), ...ofParts(info.lowered), ...info.unproven.map((u) => said(u, "unsure")).map((r) => (r.text === ORDER_TEXT && info.table.state === "verified" ? { ...r, text: ORDER_NOW } : r)), ...ofSystem(info.system)]));
  }
  const kids = info.children.filter((c) => !c.disabled).length;
  const alone: Remark[] = kids ? [{ look: "differs", text: `You see one layer. The game plays ${kids === 1 ? "another" : `${kids} others`} with it.`, todo: "Pick “Together” above the picture.", detail: [`${kids} child effect${kids > 1 ? "s are" : " is"} not played with it.`] }] : [];
  return oneOrder(joined([...ofTable(info), ...alone, ...ofHero(info.system), ...shared(info), ...ofParts(lowered(info)), ...ofSystem(info.system)]));
}

function lowered(info: EffectInfo | JointInfo): Lowered[] {
  if ("members" in info) return info.lowered;
  const parts = info.lists.flatMap((l) => l.parts).filter((p) => p.state !== "exact" && p.state !== "off");
  return parts.flatMap((p) => (p.reasons.length ? p.reasons : ["the preview does not run it as the game does"]).map((reason) => ({ class: p.class, state: p.state, reason, parts: 1 })));
}

const FEW = 3;
/** How the tags of the systems or parts go with the verdict on the whole effect. */
export function tagNote(info: EffectInfo | JointInfo, of: Verdict, each: "system" | "part"): string | null {
  if (of === "exact" || of === "seeded") return null;
  if (of === "edited") return `Each tag is for one ${each} alone, before your changes.`;
  const lead = `Each tag is for one ${each} alone. The words at the top are for the whole effect.`;
  if (of === "close" || of === "unused" || of === "sound" || (each === "part") === "members" in info) return lead;
  const names = [...new Set(lowered(info).filter((l) => said(l.reason, l.state).look === "differs").map((l) => plainName(l.class)))];
  if (!names.length) return `${lead} No ${each} is what differs here: the list at the top says what does.`;
  const shown = names.length > FEW ? [...names.slice(0, FEW), `${names.length - FEW} more`] : names;
  return `${lead} The parts that differ: ${words(shown)}. The list at the top says how, and what else does.`;
}

/** One word for what is seen: one system, or all together. Nothing changed by hand is ever called exact. `ended`: it is told to
 *  end, which abilities do in a way that is inferred. `seeded`: with a seed, which the game does not give its effects. */
export function verdict(info: EffectInfo | JointInfo | null, edited: boolean, ended = false, seeded = false): Verdict {
  if (!info) return "not";
  if (edited) return "edited";
  if (info.unstarted) return "unused";
  if (onlySound(info) && !isLayer(info)) return "sound";
  if (info.exact) return ended ? "close" : seeded ? "seeded" : "exact";
  return remarks(info).some((r) => r.look === "differs") ? "not" : "close";
}

/** What is said of an effect that nobody starts. */
export const UNUSED = "No starter was found for it in the game's data and code, so there is nothing in the game to compare it with. Language packs and addons were not searched.";

/** What is said of an effect that is only there, whatever its grade. */
export const UNNAMED = "Nothing in the game's files names it";
export const UNNAMED_WHY = `${UNNAMED}: no script, model, clip, map, panel, sound or program, and no effect that one of those names. Every file of the game was searched, addons aside. It is most likely left over, but that does not prove that the game never starts it.`;

/** The reason in one line, to stand beside the verdict. */
export function inShort(info: EffectInfo | JointInfo, of: Verdict): string | null {
  if (of === "edited") return "You changed what plays. Your mod stays as it is.";
  if (of === "unused") return UNUSED;
  if (of === "sound") return soundText(info);
  const carried = of !== "not" && info.stand && standText(info);
  if (of === "exact" || of === "seeded") return (isSpeck(info) && SPECK.text) || carried || null;
  const all = remarks(info);
  const shown = all.filter((r) => r.look === (of === "close" ? "maybe" : "differs"));
  const seen = shown.map((r) => r.text);
  // No outline was compared yet, so that is always said.
  const outline = shown.findIndex((r) => r.detail.some((d) => OUTLINE.test(d)));
  if (outline > 0) seen[0] += ` ${seen.splice(outline, 1)[0]}`;
  if (carried) seen.push(carried);
  const light = of === "close" && all.some((r) => r.look === "light");
  if (seen.length) return seen[0] + (seen.length > 1 ? ` And ${seen.length - 1} more.` : "") + (light ? " Its light or shading differs too." : "");
  if (of === "not") return brokenText(info.points.length > 0);
  return light ? "Only its light or shading differs." : "It should look the same.";
}

export function words(names: string[]): string {
  const all = [...new Set(names)];
  return all.length > 1 ? `${all.slice(0, -1).join(", ")} and ${all[all.length - 1]}` : all.join("");
}
