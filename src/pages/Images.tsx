import { copyText } from "../lib/copyText";
import { useAbilityPictures } from "../lib/abilityNames";
import { useEffect, useMemo, useRef, useState } from "react";
import { open, save } from "@tauri-apps/plugin-dialog";
import { Copy, Download, Image as ImageIcon, ImageUp, LayoutGrid, MoreHorizontal, Package, PackagePlus, SquareCheck, Undo2 } from "lucide-react";
import { sameNames, storeGroup, storeLabel, storeSections, modelHero, fileStemFor, heroPicture, pictureName } from "../lib/imageCatalog";
import { useExternalEdits } from "../lib/edits";
import { showError } from "../lib/call";
import { editCall } from "../lib/editCall";
import type { HeroNames, ImageEntry, TexturePreview } from "../lib/commands.gen";
import { filesToVpk, safeName } from "../lib/extract";
import { toast } from "../lib/toast";
import { heroCode, heroLabel, heroWords, rememberHero, useHeroNames } from "../lib/heroes";
import { openMenu, type MenuItem } from "../components/ContextMenu";
import HeroFace from "../components/HeroFace";
import HeroPick from "../components/HeroPick";
import FindBox from "../components/FindBox";
import Popover from "../components/Popover";
import ColorTool from "../components/ColorTool";
import { adjusted, isAdj, NO_ADJ, type Adj } from "../lib/adjust";
import { howOf, NOTHING, pick, reached, step, type Picks } from "../lib/pick";
import { isDark, pictureUrl } from "../lib/picture";
import { imageIn, pickImage, recolorImages, replaceImages } from "../lib/imageEdits";
import Thumb, { clearThumbs } from "../components/Thumb";
import { grouped } from "../lib/numbers";
import "./images.css";

const ROOT = "panorama/images/";
// What each chip shows: folders under panorama/images/ ("-" leaves one out).
const CATS = [
  { id: "icons", label: "Portraits", in: ["heroes/"], hint: "Cards, portraits, minimap faces, backgrounds and guns" },
  { id: "abilities", label: "Abilities", in: ["hud/abilities/"], hint: "Ability icons, by hero" },
  { id: "items", label: "Items", in: ["items/", "upgrades/"], hint: "Item icons: weapon, vitality and spirit" },
  { id: "hud", label: "HUD", in: ["hud/", "-hud/abilities/", "textures/", "masks/", "chat_wheel/"], hint: "Crosshairs, health bars, ability frames, the top bar and everything else on screen in a match" },
  { id: "map", label: "Minimap", in: ["minimap/", "npcs/", "overviews/"], hint: "The minimap, its markers and the creatures on it" },
  { id: "shop", label: "Shop", in: ["shop/"], hint: "Backgrounds, tabs and cards of the shop. They are the same for all heroes" },
  { id: "menu", label: "Menus", in: ["main_menu/", "tooltips/", "match_intro/", "post_game/", "global/", "buttons/", "control_icons/", "icons/", "hideout/"], hint: "Main menu, hero select, tooltips and the screens before and after a match" },
  { id: "ranks", label: "Ranks", in: ["ranked/", "hero_badges/"], hint: "Rank medals and hero badges" },
  { id: "all", label: "Everything", in: [""], hint: "Every picture of the game's interface" },
] as const;
type Cat = (typeof CATS)[number]["id"];
const inCat = (c: (typeof CATS)[number], path: string) => c.in.some((x) => !x.startsWith("-") && path.startsWith(ROOT + x)) && !c.in.some((x) => x.startsWith("-") && path.startsWith(ROOT + x.slice(1)));

const base = (p: string) => p.slice(p.lastIndexOf("/") + 1).replace(/\.vtex_c$/, "");
const tidy = (s: string) => s.replace(/_/g, " ").replace(/^./, (c) => c.toUpperCase());
const nice = (p: string) => tidy(base(p).replace(/_(psd|png|tga)(_[0-9a-f]{8})?$/, ""));
const displayName = (path: string) => path.startsWith(ROOT + "shop/") ? storeLabel(path) : nice(path);
/** Pictures of the hero select screen that all heroes share. */
const sharedPick = (p: string) => p.startsWith(ROOT + "main_menu/pick_screen/") ||
  p === ROOT + "main_menu/play/card_roster_subject_psd.vtex_c" || p === ROOT + "masks/hero_roster_psd.vtex_c";

function heroCatalog(images: ImageEntry[], models: string[], names: HeroNames) {
  const aliases = new Map<string, string>();
  function register(raw: string) {
    const code = heroCode(raw, names);
    aliases.set(raw, code);
    aliases.set(code, code);
    if (names.game[code]) aliases.set(names.game[code].toLowerCase().replace(/[^a-z0-9]/g, ""), code);
  }
  for (const e of images) {
    const raw = heroPicture(e.path)?.hero ?? /^hud\/abilities\/([^/]+)\//.exec(e.path.slice(ROOT.length))?.[1];
    if (raw) register(raw);
  }
  if (aliases.has("gigawatt")) aliases.set("giga", "gigawatt");
  const byHero = new Map<string, ImageEntry[]>();
  const detected = new Set<string>();
  for (const e of images) {
    const rel = e.path.slice(ROOT.length);
    // Ability folders take precedence over names in the file (e.g. hornet/vindicta_flight).
    const raw = /^hud\/abilities\/([^/]+)\//.exec(rel)?.[1] ?? heroPicture(e.path)?.hero;
    if (rel.startsWith("shop/")) continue;
    const background = /^heroes\/backgrounds\/(.+)_bg_/.exec(rel)?.[1];
    const code = raw ? aliases.get(raw) : (background && aliases.get(heroCode(background, names))) ||
      rel.split(/[/_.]/).map((part) => aliases.get(part)).find(Boolean);
    if (!code || sharedPick(e.path)) continue;
    if (!byHero.has(code)) byHero.set(code, []);
    byHero.get(code)!.push(e);
    if (e.origin === "mod") detected.add(code);
  }
  for (const path of models) {
    const code = modelHero(path, (raw) => aliases.get(raw) ?? aliases.get(heroCode(raw, names)));
    if (code && byHero.has(code)) detected.add(code);
  }
  const heroes = [...byHero.keys()].sort((a, b) => Number(detected.has(b)) - Number(detected.has(a)) ||
    (names.shown[a] ?? a).localeCompare(names.shown[b] ?? b));
  return { byHero, heroes, detected };
}

const FOLDER: Record<string, string> = {
  "hud/core": "Ability frames and core",
  "hud/healthbar": "Health bar",
  "hud/crosshair": "Crosshairs",
  "hud/top_bar": "Top bar",
  "hud/world_space": "Over heads",
  "hud/modifiers": "Buffs and debuffs",
  "hud/hero_specific": "Only for one hero",
  hud: "General",
  textures: "Textures",
  masks: "Masks",
  "items/weapon": "Weapon items",
  "items/vitality": "Vitality items",
  "items/spirit": "Spirit items",
  "items/brawl": "Street brawl items",
  "items/seasonal": "Seasonal items",
  upgrades: "Stat icons",
  "upgrades/mods_armor": "Vitality (older icons)",
  "upgrades/mods_tech": "Spirit (older icons)",
  "upgrades/mods_utility": "Utility (older icons)",
  "upgrades/mods_weapon": "Weapon (older icons)",
};

/** The pictures of one hero: portraits first, which is what most mods change. */
const PARTS = ["Portraits", "Abilities", "HUD", "Menus and events"];
const ORDER: string[] = [...PARTS, ...storeSections, ...Object.keys(FOLDER)];
const rank = (g: { id: string }) => (ORDER.includes(g.id) ? ORDER.indexOf(g.id) : 99);
type Group = { id: string; hero?: string; name?: string };
/** Where a picture belongs in the grid: a hero, or a folder. `one`: the pictures of one hero, by what they are. */
function groupOf(p: string, cat: Cat, one: boolean, names: HeroNames): Group {
  const rel = p.slice(ROOT.length);
  if (one) {
    const name = rel.startsWith("hud/abilities/") ? "Abilities" : rel.startsWith("heroes/") ? "Portraits" : rel.startsWith("hud/") ? "HUD" : "Menus and events";
    return { id: name, name };
  }
  if (rel.startsWith("shop/")) {
    const name = storeGroup(p);
    return { id: name, name: cat === "shop" ? name : `Shop: ${name.toLowerCase()}` };
  }
  const hm = heroPicture(p);
  const hero = (x: string) => ({ id: heroCode(x, names), hero: heroCode(x, names) });
  if (hm) return hero(hm.hero);
  const ab = /^hud\/abilities\/([^/]+)\//.exec(rel);
  if (ab) return hero(ab[1]);
  if (sharedPick(p)) return { id: "pick", name: "Hero select, for all heroes" };
  const dir = rel.includes("/") ? rel.slice(0, rel.lastIndexOf("/")) : "";
  return { id: dir, name: FOLDER[dir] ?? (dir ? dir.split("/").map(tidy).join(" / ") : "Other") };
}

const SIZES = [96, 128, 160, 208, 272];
/** Pictures shown at first, and how many more at the end of the page. */
const PAGE = 240;

export default function Images({ active, epoch, modName }: { active: boolean; epoch: number; modName: string }) {
  const [cat, setCat] = useState<Cat>("icons");
  const [hero, setHero] = useState<string | null>(null);
  const [mine, setMine] = useState(false);
  const [list, setList] = useState<ImageEntry[] | null>(null);
  const abilities = useAbilityPictures(active, epoch);
  const [err, setErr] = useState("");
  const [q, setQ] = useState("");
  const [group, setGroup] = useState<string | null>(null);
  const [tile, setTile] = useState(() => Number(localStorage.getItem("df.images.tile")) || 128);
  const [sel, setSel] = useState<Picks>(NOTHING);
  const [big, setBig] = useState<TexturePreview | null>(null);
  const [onPaper, setOnPaper] = useState(false);
  useEffect(() => {
    let live = true;
    if (big) void isDark(big.data_url).then((d) => live && setOnPaper(d), () => live && setOnPaper(false));
    return () => {
      live = false;
    };
  }, [big]);
  const [orig, setOrig] = useState<string | null>(null);
  const [before, setBefore] = useState(false);
  const [adj, setAdj] = useState<Adj>(NO_ADJ);
  const [shot, setShot] = useState<string | null>(null); // the big picture with `adj` on it
  const [busy, setBusy] = useState<string | null>(null);
  const [ver, setVer] = useState(0);
  const [limit, setLimit] = useState(PAGE);
  const [dropOn, setDropOn] = useState<string | null>(null);
  const scroller = useRef<HTMLDivElement>(null);
  const names = useHeroNames();

  const [models, setModels] = useState<string[]>([]);
  /** The hero of the mod was looked for, once per mod. */
  const guessed = useRef(-1);
  /** The mod that `list` was read for. */
  const listed = useRef(-1);
  useEffect(() => {
    let live = true;
    setModels([]);
    editCall("search_vpk", { query: ".vmdl_c", game: false })
      .then(({ rows }) => live && setModels(rows.filter((r) => r.path.endsWith(".vmdl_c")).map((r) => r.path)))
      .catch(() => {}); // Paths and the hero picker still work.
    return () => void (live = false);
  }, [epoch]);
  const catalog = useMemo(() => heroCatalog(list ?? [], models, names), [list, models, names]);
  useEffect(() => {
    if (guessed.current === epoch || listed.current !== epoch || !catalog.detected.size) return;
    guessed.current = epoch;
    // A mod for one hero opens at that hero.
    if (catalog.detected.size === 1) {
      setHero([...catalog.detected][0]);
      setCat("all");
    }
  }, [catalog, epoch]);

  const request = useRef(0);
  const load = () => {
    const id = ++request.current;
    return editCall("image_list", { prefix: ROOT })
      .then((l) => {
        if (id !== request.current) return;
        listed.current = epoch;
        setList(l);
        setErr("");
      })
      .catch((e) => {
        if (id === request.current) setErr(String(e));
      });
  };
  const fresh = () => {
    clearThumbs("img:");
    setVer((v) => v + 1);
    void load();
  };
  const seen = useRef<number | null>(null);
  useEffect(() => {
    if (!active || seen.current === epoch) return;
    if (seen.current !== null) {
      setQ("");
      setMine(false);
      setGroup(null);
      setHero(null);
      setCat("icons");
    }
    seen.current = epoch;
    setList(null);
    setSel(NOTHING);
    fresh();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [active, epoch]);
  useExternalEdits(() => {
    if (active) fresh();
    else seen.current = null;
  });
  useEffect(() => {
    setLimit(PAGE);
    scroller.current?.scrollTo(0, 0);
  }, [cat, group, q, mine, hero]);

  const isMine = (e: ImageEntry) => e.origin === "mod" || e.edited;
  const mineCount = useMemo(() => (list ?? []).filter(isMine).length, [list]);
  /** Of the hero, and in the mod when only that is asked for. */
  const scoped = useMemo(() => (hero ? (catalog.byHero.get(hero) ?? []) : (list ?? [])).filter((e) => !mine || isMine(e)), [list, hero, catalog, mine]);
  const cats = useMemo(() => CATS.filter((c) => c.id === "all" || scoped.some((e) => inCat(c, e.path))), [scoped]);
  const shownCat = cats.find((c) => c.id === cat) ?? cats[cats.length - 1];
  const label = (g: Group) => (g.hero ? (names.shown[g.hero] ?? tidy(g.hero)) : g.name!);
  const imageGroup = (path: string) => groupOf(path, shownCat.id, !!hero, names);
  /** What was searched for, of every kind. */
  const hits = useMemo(() => {
    const words = q.toLowerCase().split(/\s+/).filter(Boolean);
    if (!words.length) return scoped;
    return scoped.filter((e) => {
      const g = groupOf(e.path, "all", !!hero, names);
      const hay = `${e.path} ${displayName(e.path)} ${abilities.get(e.path) ?? ""} ${g.hero ? `${heroLabel(g.hero, names)} ${names.game[g.hero] ?? ""}` : g.name}`.toLowerCase();
      return words.every((w) => hay.includes(w));
    });
  }, [scoped, q, names, hero, abilities]);
  const found = useMemo(() => hits.filter((e) => inCat(shownCat, e.path)), [hits, shownCat]);
  /** While searching: how many each chip has. */
  const counts = useMemo(() => (q.trim() ? new Map(cats.map((c) => [c.id, hits.filter((e) => inCat(c, e.path)).length])) : null), [hits, cats, q]);
  const groups = useMemo(() => {
    const m = new Map<string, Group & { list: ImageEntry[] }>();
    for (const e of found) {
      const g = imageGroup(e.path);
      if (!m.has(g.id)) m.set(g.id, { ...g, list: [] });
      m.get(g.id)!.list.push(e);
    }
    return [...m.values()].sort((a, b) => Number(!a.hero) - Number(!b.hero) || rank(a) - rank(b) || label(a).localeCompare(label(b)));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [found, names]);
  const folders = groups.filter((g) => !g.hero);
  const shownGroups = group && groups.some((g) => g.id === group) ? groups.filter((g) => g.id === group) : groups;
  const order = useMemo(() => shownGroups.flatMap((g) => g.list.map((e) => e.path)), [shownGroups]);
  const edited = useMemo(() => new Set((list ?? []).filter((e) => e.edited).map((e) => e.path)), [list]);
  // What is no longer shown is not changed by accident.
  const picked = useMemo(() => order.filter((p) => sel.set.has(p)), [order, sel]);
  const main = sel.at && picked.includes(sel.at) ? sel.at : (picked[0] ?? null);
  const entry = list?.find((e) => e.path === main) ?? null;
  // Another picture starts with its own colors. Adding to what is picked keeps the ones being tried.
  const one = picked.length === 1 ? main : null;
  useEffect(() => {
    if (one) setAdj(NO_ADJ);
  }, [one]);

  useEffect(() => {
    setBig(null);
    setOrig(null);
    setBefore(false);
    if (!main) return;
    let live = true;
    editCall("preview_texture", { path: main, maxDim: 1024 })
      .then((p) => live && setBig(p))
      .catch((e) => live && showError(e, "Can't show it"));
    editCall("image_png", { path: main, original: true, max: 1024 })
      .then((u) => live && setOrig(u))
      .catch(() => {});
    return () => void (live = false);
  }, [main, ver]);
  useEffect(() => {
    setShot(null);
    if (!big || !isAdj(adj)) return;
    let live = true;
    const h = setTimeout(() => adjusted(big.data_url, adj).then((c) => live && setShot(c.toDataURL()), () => {}), 30);
    return () => {
      live = false;
      clearTimeout(h);
    };
  }, [big, adj]);

  /** What the file is called, with the hero it is of by the name now. */
  const fileName = (p: string) => abilities.get(p) ?? heroWords(displayName(p), names, groupOf(p, "all", false, names).hero ?? hero ?? "none");
  const named = (p: string) => pictureName(p, (raw) => names.shown[heroCode(raw, names)] ?? tidy(raw), fileName);
  /** What a saved file is offered as. */
  const stemFor = (p: string) => (heroPicture(p) ? fileStemFor(named(p)) : base(p).replace(/_(psd|png|tga)$/, ""));
  async function replace(paths: string[], file?: File) {
    if (busy || !paths.length) return;
    const img = file ?? (await pickImage());
    if (!img) return;
    try {
      const all = await replaceImages(paths, img, named, () => setBusy("Replacing…"));
      if (all) toast(all.length > 1 ? `Replaced ${grouped(all.length)} pictures.` : `Replaced ${named(paths[0])}.`);
      if (all) fresh();
    } catch (e) {
      showError(e, "Could not replace it");
    } finally {
      setBusy(null);
    }
  }
  /** Put the new colors on every picked picture. */
  async function applyColors() {
    const paths = [...picked];
    let done = 0;
    try {
      await recolorImages(paths, adj, (n) => {
        done = n;
        if (n < paths.length) setBusy(`Recoloring ${grouped(n + 1)} of ${grouped(paths.length)}…`);
      });
      toast(`Recolored ${done} picture${done === 1 ? "" : "s"}.`);
      setAdj(NO_ADJ);
    } catch (e) {
      toast(`${done ? `Recolored ${done}, then stopped` : "Could not recolor"}: ${e}`);
    } finally {
      setBusy(null);
      fresh();
    }
  }
  async function revert(paths: string[]) {
    if (!paths.length) return;
    await editCall("texture_revert", { paths }).catch((e) => showError(e));
    fresh();
  }
  async function savePng(paths: string[]) {
    try {
      if (paths.length === 1) {
        const out = await save({ title: "Save the picture", defaultPath: safeName(stemFor(paths[0])) + ".png", filters: [{ name: "PNG", extensions: ["png"] }] });
        if (!out) return;
        await editCall("image_save", { path: paths[0], out });
        toast(`Saved ${out}`);
      } else {
        const dir = await open({ directory: true, title: `Where to save ${grouped(paths.length)} pictures` });
        if (typeof dir !== "string") return;
        toast(`Saved ${await editCall("images_save", { paths, dir })} pictures in ${dir}`);
      }
    } catch (e) {
      showError(e, "Could not save");
    }
  }
  const more = (paths: string[]): MenuItem[] => [
    { label: paths.length > 1 ? "Save as PNG files…" : "Save as PNG…", icon: Download, run: () => void savePng(paths) },
    { label: "Save as its own VPK…", icon: PackagePlus, run: () => void filesToVpk(paths.length > 1 ? "images" : stemFor(paths[0]), { paths }) },
    { label: "Copy path", icon: Copy, run: () => void copyText(paths.join("\n")) },
  ];
  const menu = (e: React.MouseEvent, path: string) => {
    const paths = sel.set.has(path) ? picked : [path];
    if (!sel.set.has(path)) setSel({ set: new Set([path]), at: path });
    const edits = paths.filter((p) => edited.has(p));
    openMenu(e, [
      { title: paths.length > 1 ? `${grouped(paths.length)} pictures` : named(path) },
      { label: "Replace…", icon: ImageUp, keys: "Enter", run: () => void replace(paths) },
      { label: "Back to the original", icon: Undo2, keys: "Del", off: !edits.length, run: () => void revert(edits) },
      { label: "Pick the whole group", icon: SquareCheck, run: () => setSel({ set: new Set(groups.find((g) => g.list.some((x) => x.path === path))?.list.map((x) => x.path)), at: path }) },
      "line",
      ...more(paths),
    ]);
  };

  // A picture dropped on a tile replaces that one, or every picked one.
  const dropProps = (path: string, key = path) => ({
    onDragOver: (ev: React.DragEvent) => {
      if (![...ev.dataTransfer.types].includes("Files")) return;
      ev.preventDefault();
      ev.stopPropagation();
      setDropOn(key);
    },
    onDragLeave: () => setDropOn((d) => (d === key ? null : d)),
    onDrop: (ev: React.DragEvent) => {
      ev.preventDefault();
      ev.stopPropagation();
      setDropOn(null);
      const file = imageIn(ev.dataTransfer);
      if (!file) return toast("Drop a picture: PNG, JPG or WebP.");
      if (!sel.set.has(path)) setSel({ set: new Set([path]), at: path });
      void replace(sel.set.has(path) ? picked : [path], file);
    },
  });
  useEffect(() => {
    if (!active) return;
    const paste = (e: ClipboardEvent) => {
      const file = imageIn(e.clipboardData);
      if (!file || !picked.length || (e.target as HTMLElement).closest?.("input, textarea")) return;
      e.preventDefault();
      void replace(picked, file);
    };
    window.addEventListener("paste", paste);
    return () => window.removeEventListener("paste", paste);
  });

  const key = (e: React.KeyboardEvent) => {
    if ((e.target as HTMLElement).tagName === "INPUT") return;
    const tiles = [...(scroller.current?.querySelectorAll<HTMLElement>(".ip-tile") ?? [])];
    const last = e.shiftKey ? reached(sel, order, true) : main;
    const here = tiles.findIndex((t) => t.dataset.path === last);
    let to: string | null = null;
    if (e.key === "ArrowLeft" || e.key === "ArrowRight") to = step(order, last, e.key === "ArrowRight" ? 1 : -1);
    else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      // The nearest tile of the next row, also across groups.
      const from = tiles[here]?.getBoundingClientRect();
      const down = e.key === "ArrowDown";
      const next = from && tiles.map((t) => ({ t, r: t.getBoundingClientRect() })).filter(({ r }) => (down ? r.top > from.top + 4 : r.top < from.top - 4)).sort((a, b) => (down ? a.r.top - b.r.top : b.r.top - a.r.top) || Math.abs(a.r.left - from.left) - Math.abs(b.r.left - from.left))[0];
      to = next?.t.dataset.path ?? (from ? null : (order[0] ?? null));
    } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "a") setSel((s) => ({ set: new Set(order), at: s.at }));
    else if (e.key === "Enter") void replace(picked);
    else if (e.key === "Delete") void revert(picked.filter((p) => edited.has(p)));
    else if (e.key === "Escape") setSel(NOTHING);
    else return;
    e.preventDefault();
    if (!to) return;
    setSel((s) => pick(s, order, to, { shift: e.shiftKey }));
    requestAnimationFrame(() => scroller.current?.querySelector(`[data-path="${CSS.escape(to)}"]`)?.scrollIntoView({ block: "nearest" }));
  };

  // The game has a PNG and a PSD of some portraits.
  const variants = useMemo(
    () =>
      sameNames(found.map((e) => e.path), (p) => {
        const m = heroPicture(p);
        return m && { of: m.hero + "_" + m.label, label: m.kind === "sm" && m.label === "Small portrait" ? "Small" : m.label };
      }),
    [found],
  );
  const pickHero = (h: string | null) => {
    setHero(h);
    if (h) rememberHero(h, names);
    setGroup(null);
    setCat(h ? "all" : "icons");
  };
  const px = Math.min(512, Math.ceil((tile * Math.min(2, window.devicePixelRatio || 1)) / 64) * 64);
  const end = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!end.current) return;
    const o = new IntersectionObserver((e) => e.some((x) => x.isIntersecting) && setLimit((l) => l + PAGE), { root: scroller.current, rootMargin: "600px" });
    o.observe(end.current);
    return () => o.disconnect();
  });
  let left = limit;
  return (
    <div className="ip">
      <div className="ip-main">
        <div className="ip-top">
          <HeroPick heroes={catalog.heroes.map((id) => ({ id, note: catalog.detected.has(id) ? "in your mod" : undefined }))} value={hero} all="All heroes" onPick={pickHero} disabled={!list} />
          <FindBox shortcut label="Search pictures" placeholder="Search pictures" value={q} onChange={setQ} />
          <button className={"chip" + (mine ? " on" : "")} aria-pressed={mine} disabled={!mineCount && !mine} title={`Only what is in ${modName}`} onClick={() => setMine(!mine)}>
            In my mod {mineCount > 0 && <span className="muted">{grouped(mineCount)}</span>}
          </button>
          <Popover bare className="icon-btn" title="Size of the pictures" label={<LayoutGrid size={16} aria-label="Size of the pictures" />}>
            <h4 className="pop-h">Size of the pictures</h4>
            <input
              type="range"
              aria-label="Size of the pictures"
              min={SIZES[0]}
              max={SIZES[SIZES.length - 1]}
              step={8}
              value={tile}
              onChange={(e) => {
                setTile(+e.target.value);
                localStorage.setItem("df.images.tile", e.target.value);
              }}
            />
          </Popover>
        </div>
        <div className="ip-cats">
          <div className="chips" role="group" aria-label="What to show">
            {cats.map((c) => (
              <button key={c.id} className={"chip" + (c === shownCat ? " on" : "")} aria-pressed={c === shownCat} title={c.hint} onClick={() => (setCat(c.id), setGroup(null))}>
                {c.label} {counts && <span className="muted">{grouped(counts.get(c.id) ?? 0)}</span>}
              </button>
            ))}
          </div>
          {!hero && folders.length > 1 && shownCat.id !== "all" && (
            <div className="chips ip-subs" role="group" aria-label="Part">
              {folders.map((g) => (
                <button key={g.id} className={"chip" + (group === g.id ? " on" : "")} aria-pressed={group === g.id} onClick={() => setGroup(group === g.id ? null : g.id)}>
                  {label(g)} <span className="muted">{grouped(g.list.length)}</span>
                </button>
              ))}
            </div>
          )}
        </div>
        <div className="ip-grid" ref={scroller} tabIndex={0} role="listbox" aria-label="Pictures" aria-multiselectable style={{ "--tile": `${tile}px` } as React.CSSProperties} onKeyDown={key} onClick={(e) => e.target === e.currentTarget && setSel(NOTHING)}>
          {err && <p className="vfx-err small">{err}</p>}
          {!list && !err && <p className="muted ip-msg">Reading the game's pictures…</p>}
          {list && !found.length && !err && (
            <div className="muted ip-msg">
              <p>{q ? (hits.length ? `No picture in ${shownCat.label} has that name.` : "No picture has that name.") : mine ? "Nothing here is in your mod yet." : "No pictures here."}</p>
              {(q || mine) && (
                <button onClick={() => (q && hits.length ? setCat("all") : (setQ(""), setMine(false)), setGroup(null))}>{q && hits.length ? `Show the ${grouped(hits.length)} found elsewhere` : q ? "Clear the search" : "Show everything"}</button>
              )}
            </div>
          )}
          {shownGroups.map((g) => {
            if (left <= 0) return null;
            const part = g.list.slice(0, left);
            left -= part.length;
            return (
              <section key={g.id}>
                {(shownGroups.length > 1 || g.hero) && (
                  <h3>
                    {g.hero && <HeroFace hero={g.hero} size={24} />}
                    {label(g)} <span className="muted">{grouped(g.list.length)}</span>
                    <button className="small-btn" onClick={() => setSel({ set: new Set(g.list.map((x) => x.path)), at: g.list[0].path })}>
                      Pick all
                    </button>
                  </h3>
                )}
                <div className="ip-tiles">
                  {part.map((e) => {
                    const hm = heroPicture(e.path);
                    const on = sel.set.has(e.path);
                    return (
                      <div
                        key={e.path}
                        data-path={e.path}
                        role="option"
                        aria-selected={on}
                        className={`ip-tile${on ? " on" : ""}${dropOn === e.path ? " drop" : ""}`}
                        onClick={(ev) => setSel((s) => pick(s, order, e.path, howOf(ev)))}
                        onDoubleClick={() => void replace([e.path])}
                        onContextMenu={(ev) => menu(ev, e.path)}
                        {...dropProps(e.path)}
                        title={e.path}
                      >
                        <Thumb stay paper id={`img:${ver}:${px}:${e.path}`} className="ip-thumb" load={() => pictureUrl(e.path, px)} fallback={<ImageIcon size={20} />} />
                        <span className="ip-name">
                          {hm ? (variants.get(e.path) ?? hm.label) : fileName(e.path)}
                          {e.edited ? <i className="ip-dot" title="You changed it" /> : e.origin === "mod" && <Package size={12} aria-label="In your mod" />}
                        </span>
                      </div>
                    );
                  })}
                </div>
              </section>
            );
          })}
          {order.length > limit && <div ref={end} className="ip-end" />}
        </div>
      </div>
      {entry && main && (
        <aside className="insp" aria-label="The picked picture">
          <div className={"insp-pic" + (dropOn === "big" ? " drop" : "") + (onPaper ? " paper" : "")} {...dropProps(main, "big")}>
            {big ? <img src={before ? (orig ?? big.data_url) : (shot ?? big.data_url)} alt="" style={{ maxWidth: Math.min(big.source_width * 2, 1024) }} /> : <span className="muted small">Reading it…</span>}
            {orig && (entry.edited || shot) && (
              <span className="seg">
                <button className={before ? "on" : ""} aria-pressed={before} onClick={() => setBefore(true)}>
                  Before
                </button>
                <button className={before ? "" : "on"} aria-pressed={!before} onClick={() => setBefore(false)}>
                  After
                </button>
              </span>
            )}
          </div>
          <div>
            <h2>{picked.length > 1 ? `${grouped(picked.length)} pictures` : named(main)}</h2>
            <p className="muted small">
              {picked.length > 1 ? "Changes go to all of them" : big ? `${big.source_width}×${big.source_height}` : " "}
              {picked.length === 1 && (entry.edited ? ", changed" : entry.origin === "mod" ? ", in your mod" : "")}
            </p>
          </div>
          <div className="insp-acts">
            <button className="primary" disabled={!!busy} title="Or drop a picture on it, or paste one (Ctrl+V)" onClick={() => void replace(picked)}>
              <ImageUp size={15} /> {busy ?? "Replace…"}
            </button>
            {picked.some((p) => edited.has(p)) && (
              <button className="icon-btn" disabled={!!busy} title="Back to the original (Del)" aria-label="Back to the original" onClick={() => void revert(picked.filter((p) => edited.has(p)))}>
                <Undo2 size={16} />
              </button>
            )}
            <button className="icon-btn" title="More" aria-label="More" aria-haspopup="menu" onClick={(e) => openMenu(e, more(picked))}>
              <MoreHorizontal size={16} />
            </button>
          </div>
          <ColorTool adj={adj} setAdj={setAdj} busy={!!busy} count={picked.length} onApply={() => void applyColors()} />
        </aside>
      )}
    </div>
  );
}
