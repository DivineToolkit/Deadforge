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

/** Names for pictures that share one, told apart by their format: "Card (PNG)". `name` = null leaves a picture out. */
export function sameNames(paths: string[], name: (path: string) => { of: string; label: string } | null): Map<string, string> {
  const groups = new Map<string, string[]>();
  for (const p of paths) {
    const n = name(p);
    if (n) groups.set(n.of, [...(groups.get(n.of) ?? []), p]);
  }
  const out = new Map<string, string>();
  for (const same of groups.values()) {
    if (same.length < 2) continue;
    for (const p of same) {
      const format = /_(png|psd|tga)(?:_|\.|$)/.exec(p.slice(p.lastIndexOf("/") + 1))?.[1];
      if (format) out.set(p, `${name(p)!.label} (${format.toUpperCase()})`);
    }
  }
  return out;
}
