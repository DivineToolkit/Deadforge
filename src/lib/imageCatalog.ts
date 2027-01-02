/** Resolve model directories before trying the file stem. Models often live in
 * heroes_staging or heroes_wip, with a version suffix on the directory. */
export function modelHero(path: string, resolve: (name: string) => string | undefined) {
  const match = /^models\/heroes(?:_[^/]+)?\/([^/]+)\/(?:.*\/)?([^/]+)\.vmdl_c$/.exec(path);
  if (!match) return;
  const folder = match[1].replace(/_v\d+$/, "");
  if (folder === "prof_dynamo") return resolve("dynamo");
  return resolve(folder) ?? resolve(match[2]) ?? resolve(folder.split("_")[0]);
}

export const storeSections = [
  "Backgrounds", "Tabs", "Cards", "Filters", "Prices", "Tooltips", "Stickers",
  "Corrupted items", "Stats", "Logos and UI",
] as const;

export function storeGroup(path: string): typeof storeSections[number] {
  const file = path.slice(path.lastIndexOf("/") + 1);
  if (path.includes("/corrupted_items/")) return "Corrupted items";
  if (path.includes("/filters/")) return "Filters";
  if (path.includes("/cards/") || file.startsWith("card_backer")) return "Cards";
  if (file.startsWith("catalog_tooltip")) return "Tooltips";
  if (file.startsWith("catalog_shop_tab")) return "Tabs";
  if (file.startsWith("catalog_shop_")) return "Backgrounds";
  if (file.startsWith("price")) return "Prices";
  if (file.startsWith("sticker_")) return "Stickers";
  if (/^(keystat_|enhanced_|icon_power)/.test(file)) return "Stats";
  return "Logos and UI";
}

export function storeLabel(path: string) {
  const file = path.slice(path.lastIndexOf("/") + 1);
  const label = file.replace(/_(png|psd|tga)(_[0-9a-f]{8})?\.vtex_c$/, "")
    .replace(/^catalog_shop_|^catalog_tooltip_|^shopitem_|^keystat_|^sticker_upgrade_/, "")
    .replace(/^card_backer_/, "").replace(/^tab_icon_/, "icon_")
    .replace(/^bg_/, "").replace(/_bg$/, "").replace(/^generic_bg2$/, "generic")
    .replace(/_sm$/, "_small").replace(/_t([1-4])$/, "_tier_$1").replace(/_/g, " ");
  const variant = /^card_backer_(png|psd)\./.exec(file)?.[1];
  return label.charAt(0).toUpperCase() + label.slice(1) + (variant ? " (" + variant.toUpperCase() + ")" : "");
}

const HERO = /^([a-z0-9]+?)_(card_critical|card_gloat|card|mm|sm|vertical|bg|gun)(?:_|$)/;
export const PICTURE_KIND: Record<string, string> = {
  card: "Card", card_critical: "Card, low health", card_gloat: "Card, gloating", mm: "Minimap", sm: "Small portrait", vertical: "Tall portrait", bg: "Background", gun: "Gun",
};
const stemOf = (p: string) => p.slice(p.lastIndexOf("/") + 1).replace(/\.vtex_c$/, "").replace(/_(psd|png|tga)(_[0-9a-f]{8})?$/, "");

/** A hero's picture by its file, `<hero>_<kind>[_<what else>]`. */
export function heroPicture(path: string): { hero: string; kind: string; label: string } | null {
  if (!path.startsWith("panorama/images/heroes/")) return null;
  const file = stemOf(path);
  const m = HERO.exec(file);
  if (!m) return null;
  const more = file.slice(m[0].length).replace(/_/g, " ").trim();
  return { hero: m[1], kind: m[2], label: PICTURE_KIND[m[2]] + (more ? `, ${more}` : "") };
}

/** A picture as the creator knows it: "Abrams card". `other` names what is no hero's. */
export function pictureName(path: string, heroName: (raw: string) => string, other: (path: string) => string): string {
  const p = heroPicture(path);
  return p ? `${heroName(p.hero)} ${p.label.charAt(0).toLowerCase()}${p.label.slice(1)}` : other(path);
}

/** The name a file is offered under. */
export const fileStemFor = (name: string) => name.toLowerCase().replace(/[^a-z0-9]+/g, "_").replace(/^_|_$/g, "");

/** Names for pictures that share one, told apart by their format, "Card (PNG)", or by a number. `name` = null leaves a picture out. */
export function sameNames(paths: string[], name: (path: string) => { of: string; label: string } | null): Map<string, string> {
  const groups = new Map<string, string[]>();
  for (const p of paths) {
    const n = name(p);
    if (n) groups.set(n.of, [...(groups.get(n.of) ?? []), p]);
  }
  const out = new Map<string, string>();
  for (const same of groups.values()) {
    if (same.length < 2) continue;
    const formatOf = (p: string) => /_(png|psd|tga)(?:_|\.|$)/.exec(p.slice(p.lastIndexOf("/") + 1))?.[1];
    const several = new Set(same.map(formatOf)).size > 1;
    const said = new Map<string, number>();
    // The shorter file name is the plain one: it keeps the name without a number.
    for (const p of [...same].sort((a, b) => a.length - b.length)) {
      const format = formatOf(p);
      if (!format) continue;
      const label = name(p)!.label + (several ? ` (${format.toUpperCase()})` : "");
      const n = (said.get(label) ?? 0) + 1;
      said.set(label, n);
      out.set(p, n > 1 ? `${label} ${n}` : label);
    }
  }
  return out;
}
