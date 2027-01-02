import { useAbilityPictures } from "../lib/abilityNames";
import { useEffect, useMemo, useRef, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { Check, FileUp, ImageUp, Loader2, MoreHorizontal, Type, Undo2 } from "lucide-react";
import { useExternalEdits, useModelSwaps } from "../lib/edits";
import { call, showError } from "../lib/call";
import { fetchOpening } from "../lib/backend";
import ModelPreview from "../components/ModelPreview";
import type { BoneConstraint } from "../types";
import type { Font, Hero, HeroText, Picture } from "../lib/commands.gen";
import { sizedTitle } from "../lib/titleSize";
import { editCall } from "../lib/editCall";
import { imageIn, pickImage, recolorImages, replaceImages } from "../lib/imageEdits";
import { rememberedHero, rememberHero, useHeroNames } from "../lib/heroes";
import { toast } from "../lib/toast";
import ColorTool from "../components/ColorTool";
import { adjusted, isAdj, NO_ADJ, type Adj } from "../lib/adjust";
import { openMenu } from "../components/ContextMenu";
import FindBox from "../components/FindBox";
import HeroPick from "../components/HeroPick";
import Popover from "../components/Popover";
import "./images.css";
import "./hero-select.css";

type Preview = { data_url: string; source_width: number; source_height: number };
/** "title", "name", or the path of a picture. */
type Part = string;

const ROLE: Record<string, string> = {
  tile: "Roster tile",
  background: "Background",
  card: "Card",
  card_critical: "Card, low health",
  card_gloat: "Card, gloating",
  small: "Small portrait",
  minimap: "Minimap face",
  gun: "Gun",
  ability: "Ability",
};
const svgUrl = (svg: string) => `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`;
const isFiles = (e: React.DragEvent) => [...e.dataTransfer.types].includes("Files");

/** The hero in 3D, as the mod has it, in the place where the game puts it. Without a word when it cannot be shown: nothing here is changed by it. */
function Standing({ path, ver }: { path: string; ver: string }) {
  const [sum, setSum] = useState<{ constraints?: BoneConstraint[] } | null>(null);
  // Heroes that are only passed by on the way to another are not built.
  const [wanted, setWanted] = useState(false);
  useEffect(() => {
    const t = setTimeout(() => setWanted(true), 350);
    return () => clearTimeout(t);
  }, []);
  useEffect(() => {
    if (!wanted) return;
    let live = true;
    call("model_preview", { path }).then((s) => live && setSum(s as { constraints?: BoneConstraint[] }), () => {});
    return () => {
      live = false;
    };
  }, [wanted, path, ver]);
  return <div className="hs-model">{wanted && <ModelPreview stage id={`${path} ${ver}`} load={() => call("model_preview_glb", { path })} opening={() => fetchOpening(path)} constraints={sum?.constraints} />}</div>;
}

/** One hero's page of the game's select screen: click a part to change it. */
export default function HeroSelect({ active, epoch }: { active: boolean; epoch: number }) {
  const names = useHeroNames();
  const abilityNames = useAbilityPictures(active, epoch);
  const [heroes, setHeroes] = useState<Hero[] | null>(null);
  const [err, setErr] = useState("");
  const [code, setCode] = useState("");
  const [text, setText] = useState<HeroText | null>(null);
  const [pics, setPics] = useState<Record<string, Preview>>({});
  const [edited, setEdited] = useState<Set<string>>(new Set());
  const [part, setPart] = useState<Part>("title");
  const [dropOn, setDropOn] = useState<Part | null>(null);
  const [busy, setBusy] = useState("");
  const [ver, setVer] = useState(0);
  const [adj, setAdj] = useState<Adj>(NO_ADJ);
  /** The title being written, shown in its place before it is used. */
  const [draft, setDraft] = useState("");
  const [shot, setShot] = useState<string | null>(null);

  const fresh = () => setVer((v) => v + 1);
  const seen = useRef<number | null>(null);
  useEffect(() => {
    if (!active || seen.current === epoch) return;
    seen.current = epoch;
    setHeroes(null);
    setPics({});
    setErr("");
    editCall("select_heroes")
      .then((l) => {
        const sorted = [...l].sort((a, b) => Number(b.in_mod) - Number(a.in_mod) || (names.shown[a.code] ?? a.code).localeCompare(names.shown[b.code] ?? b.code));
        setHeroes(sorted);
        const first = rememberedHero(sorted.map((h) => h.code), sorted.filter((h) => h.in_mod).map((h) => h.code), names) ?? sorted[0]?.code ?? "";
        setCode((c) => (sorted.some((h) => h.code === c) && sorted.find((h) => h.code === c)!.in_mod ? c : first));
        fresh();
      })
      .catch((e) => setErr(String(e)));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [active, epoch]);
  useExternalEdits(fresh);
  // The hero in 3D is built anew when its model was replaced.
  const [swaps, setSwaps] = useState(0);
  useModelSwaps(() => setSwaps((n) => n + 1));

  const hero = heroes?.find((h) => h.code === code) ?? null;
  const pic = (role: string) => hero?.pictures.find((p) => p.role === role) ?? null;
  const current = hero?.pictures.find((p) => p.path === part) ?? null;

  useEffect(() => {
    setPics({});
    setText(null);
    setPart("title");
  }, [code]);
  useEffect(() => {
    if (!hero || !active) return;
    let live = true;
    editCall("select_text", { code: hero.code })
      .then((t) => live && setText(t))
      .catch((e) => live && showError(e));
    editCall("texture_edits")
      .then((l) => live && setEdited(new Set(l.map((x) => x.path))))
      .catch(() => {});
    // A small one at once: the large one takes longer.
    for (const { path } of hero.pictures.filter((p) => p.role === "background"))
      editCall("preview_texture", { path, maxDim: 320 })
        .then((p) => live && setPics((m) => (m[path] ? m : { ...m, [path]: p })))
        .catch(() => {});
    for (const { path, role } of hero.pictures)
      editCall("preview_texture", { path, maxDim: role === "background" ? 1600 : 512 })
        .then((p) => live && setPics((m) => ({ ...m, [path]: p })))
        .catch(() => {});
    return () => {
      live = false;
    };
  }, [hero, ver, active]);

  useEffect(() => void setAdj(NO_ADJ), [part]);
  const shown = current ? pics[current.path] : undefined;
  useEffect(() => {
    setShot(null);
    if (!shown || !isAdj(adj)) return;
    let live = true;
    const h = setTimeout(() => adjusted(shown.data_url, adj).then((c) => live && setShot(c.toDataURL()), () => {}), 30);
    return () => {
      live = false;
      clearTimeout(h);
    };
  }, [shown, adj]);

  /** Do a change, say how it went, and show the result. */
  async function run(what: string, f: () => Promise<string | void | null>) {
    setBusy(what);
    try {
      const said = await f();
      if (said) toast(said);
    } catch (e) {
      showError(e);
    } finally {
      setBusy("");
      fresh();
    }
  }
  const setTitle = (svg: string) => run("Changing…", () => editCall("hero_title_set", { code, svg }).then(() => "Title changed."));
  async function replace(path: string, file: File) {
    const role = hero?.pictures.find((p) => p.path === path)?.role ?? "";
    await run("", async () => {
      const x = (await replaceImages([path], file, () => ROLE[role] ?? "Picture", () => setBusy("Replacing…")))?.[0];
      if (!x) return null;
      if (role === "ability" && x.transparent < 0.02) return "That picture has no see-through parts, so the game shows a solid square. Use a PNG with a transparent background.";
      return `Replaced the ${(ROLE[role] ?? "picture").toLowerCase()}.`;
    });
  }
  async function drop(e: React.DragEvent, to: Part) {
    e.preventDefault();
    setDropOn(null);
    const f = e.dataTransfer.files?.[0];
    if (!f) return;
    setPart(to);
    if (to === "title") return /\.svg$/i.test(f.name) ? void setTitle(await f.text()) : toast("The title takes an SVG file.");
    const file = imageIn(e.dataTransfer);
    if (to !== "name") file ? await replace(to, file) : toast("Drop a picture: PNG, JPG or WebP.");
  }
  // A copied picture goes on the picked part, as on Icons & HUD.
  useEffect(() => {
    if (!active || !current) return;
    const paste = (e: ClipboardEvent) => {
      const file = imageIn(e.clipboardData);
      if (!file || busy || (e.target as HTMLElement).closest?.("input, textarea")) return;
      e.preventDefault();
      void replace(current.path, file);
    };
    window.addEventListener("paste", paste);
    return () => window.removeEventListener("paste", paste);
  });

  /** What makes something on the stage a part you can pick and drop on. */
  const bind = (id: Part, label: string) => ({
    className: `hs-part${part === id ? " on" : ""}${dropOn === id ? " drop" : ""}`,
    onClick: (e: React.MouseEvent) => {
      e.stopPropagation();
      setPart(id);
    },
    title: label,
    "aria-label": label,
    "aria-pressed": part === id,
    onDragOver: (e: React.DragEvent) => {
      if (!isFiles(e)) return;
      e.preventDefault();
      e.stopPropagation();
      setDropOn(id);
    },
    onDragLeave: () => setDropOn((d) => (d === id ? null : d)),
    onDrop: (e: React.DragEvent) => {
      e.stopPropagation();
      void drop(e, id);
    },
  });
  const img = (p: Picture) => {
    const x = p.path === part && shot ? shot : pics[p.path]?.data_url;
    // The game draws ability icons in one color, through their transparency.
    if (x && p.role === "ability") return <span className="hs-icon" style={{ maskImage: `url("${x}")`, WebkitMaskImage: `url("${x}")` }} />;
    return x ? <img src={x} alt="" draggable={false} /> : <Loader2 size={16} className="spin muted" aria-label="Loading" />;
  };

  const background = pic("background");
  const tile = pic("tile");
  const abilities = hero?.pictures.filter((p) => p.role === "ability") ?? [];
  const others = hero?.pictures.filter((p) => !["tile", "background", "ability"].includes(p.role)) ?? [];
  const changes = hero ? hero.pictures.filter((p) => edited.has(p.path)).length + Number(!!text?.title_edited) + Number(!!text?.name_edited) : 0;

  const say = (text: string) => (
    <div className="empty-page">
      <p className="muted">{text}</p>
    </div>
  );
  if (err) return say(err);
  if (!heroes) return say("Reading the heroes…");
  if (!hero) return say("No heroes found. Link the game VPK in the VPK Browser.");
  const title = part === "title" && draft ? draft : text?.title;
  return (
    <div className="ip hs">
      <div className="ip-main">
        <div className="ip-top">
          <HeroPick heroes={heroes.map((h) => ({ id: h.code, note: h.in_mod ? "in your mod" : undefined }))} value={code} onPick={(h) => h && (setCode(h), rememberHero(h, names))} />
          <span className="muted small">{changes ? `${changes} part${changes === 1 ? "" : "s"} changed` : "Click a part to change it, or drop a picture on it."}</span>
        </div>
        <div className="hs-mid">
          <div className="hs-stage">
            {background ? <button {...bind(background.path, "Background")} className={bind(background.path, "").className + " hs-bg"}>{img(background)}</button> : <div className="hs-bg muted small">This hero has no background picture.</div>}
            {hero.model && <Standing key={hero.model} path={hero.model} ver={`${epoch} ${swaps}`} />}
            {tile && <button {...bind(tile.path, "Roster tile")} className={bind(tile.path, "").className + " hs-tile"}>{img(tile)}</button>}
            <button {...bind("name", "Name in lists")} className={bind("name", "").className + " hs-name"}>{text?.name ?? "…"}</button>
            {hero.titles.length > 0 && (
              <button {...bind("title", "Title")} className={bind("title", "").className + " hs-title"}>{title ? <img src={svgUrl(title)} alt={text?.name ?? ""} draggable={false} /> : "…"}</button>
            )}
            <div className="hs-abilities">
              {abilities.map((p, i) => (
                <button key={p.path + i} {...bind(p.path, abilityNames.get(p.path) ?? `Ability ${i + 1}`)}>{img(p)}</button>
              ))}
            </div>
          </div>
        </div>
        <div className="hs-others">
          {others.map((p) => (
            <button key={p.path} {...bind(p.path, ROLE[p.role])}>
              <span className="hs-thumb">{img(p)}</span>
              <small>{ROLE[p.role]}{edited.has(p.path) && <i className="ip-dot" title="You changed it" />}</small>
            </button>
          ))}
        </div>
      </div>
      <aside className="insp" key={part} aria-label="The picked part">
        {part === "title" ? (
          <TitleTool key={code} name={text?.name ?? ""} busy={busy} edited={!!text?.title_edited} onUse={setTitle} onDraft={setDraft} onReset={() => void run("", () => editCall("texture_revert", { paths: hero.titles }))} />
        ) : part === "name" ? (
          <NameTool key={code + (text?.name ?? "")} name={text?.name ?? ""} busy={!!busy} edited={!!text?.name_edited} onSet={(name) => void run("Renaming…", () => editCall("hero_name_set", { code, name }).then(() => (name ? `Called ${name} in every language.` : "Back to the old name.")))} />
        ) : current ? (
          <>
            <div className="insp-pic">{img(current)}</div>
            <div>
              <h2>{abilityNames.get(current.path) ?? ROLE[current.role]}</h2>
              <p className="muted small">{shown ? `${shown.source_width}×${shown.source_height}` : "\u00a0"}{edited.has(current.path) && ", changed"}</p>
            </div>
            <div className="insp-acts">
              <button className="primary" disabled={!!busy} title="Or drop a picture on it, or paste one (Ctrl+V)" onClick={() => void pickImage().then((f) => (f ? replace(current.path, f) : undefined))}>
                <ImageUp size={15} /> {busy || "Replace…"}
              </button>
              {edited.has(current.path) && (
                <button className="icon-btn" disabled={!!busy} title="Back to the original" aria-label="Back to the original" onClick={() => void run("", () => editCall("texture_revert", { paths: [current.path] }))}>
                  <Undo2 size={16} />
                </button>
              )}
            </div>
            {current.role === "ability" ? (
              <p className="muted small">The game draws ability icons in one color: only the shape of the see-through parts counts.</p>
            ) : (
              <ColorTool adj={adj} setAdj={setAdj} busy={!!busy} onApply={() => void run("Recoloring…", () => recolorImages([current.path], adj).then(() => { setAdj(NO_ADJ); return "Recolored."; }))} />
            )}
          </>
        ) : null}
      </aside>
    </div>
  );
}

const same = (a: Font, b: Font | null) => a.path === b?.path && a.index === b.index;
function TitleTool({ name, busy, edited, onUse, onDraft, onReset }: { name: string; busy: string; edited: boolean; onUse: (svg: string) => Promise<void>; /** What is being written, to show in its place. */ onDraft: (svg: string) => void; onReset: () => void }) {
  const [fonts, setFonts] = useState<Font[]>([]);
  const [find, setFind] = useState("");
  const [font, setFont] = useState<Font | null>(null);
  const [typed, setTyped] = useState<string | null>(null);
  const [color, setColor] = useState("#ffffff");
  const [spacing, setSpacing] = useState(0);
  const [size, setSize] = useState(100);
  const [height, setHeight] = useState(100);
  const [drawn, setSvg] = useState("");
  const svg = useMemo(() => sizedTitle(drawn, size, height), [drawn, size, height]);
  const [bad, setBad] = useState("");
  const words = typed ?? name.toUpperCase();
  /** Something here was changed: until then the stage shows the title the hero has. */
  const [touched, setTouched] = useState(false);
  useEffect(() => {
    onDraft(touched ? svg : "");
    return () => onDraft("");
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [svg, touched]);
  useEffect(() => {
    editCall("title_fonts").then(
      (l) => {
        setFonts(l);
        setFont((f) => f ?? l.find((x) => x.name === "Impact") ?? l[0] ?? null);
      },
      (e) => setBad(`The fonts could not be read: ${e}`),
    );
  }, []);
  useEffect(() => {
    if (!font || !words.trim()) return void setSvg("");
    let live = true;
    const h = setTimeout(() => {
      editCall("title_draw", { text: words, font: font.path, index: font.index, color, spacing }).then(
        (s) => live && (setSvg(s), setBad("")),
        (e) => live && (setSvg(""), setBad(String(e))),
      );
    }, 120);
    return () => {
      live = false;
      clearTimeout(h);
    };
  }, [words, font, color, spacing]);
  const list = useMemo(() => fonts.filter((f) => f.name.toLowerCase().includes(find.toLowerCase())), [fonts, find]);
  async function pickFont() {
    const f = await open({ multiple: false, title: "Pick a font", filters: [{ name: "Font", extensions: ["ttf", "otf", "ttc"] }] });
    if (typeof f === "string") (setTouched(true), setFont({ name: f.split(/[\\/]/).pop()!, path: f, index: 0 }));
  }
  async function pickSvg() {
    const f = await open({ multiple: false, title: "Title picture", filters: [{ name: "SVG", extensions: ["svg"] }] });
    if (typeof f === "string") await editCall("svg_read", { path: f }).then(onUse, (e) => showError(e));
  }
  const touch = <T,>(set: (v: T) => void) => (v: T) => (setTouched(true), set(v));
  const slide = (label: string, value: number, set: (v: number) => void, min: number, max: number, step: number, home: number, unit: string, tip: string) => (
    <label className="ct-slide" title={tip} onDoubleClick={() => set(home)}>
      <span>{label}</span>
      <input type="range" min={min} max={max} step={step} value={value} onChange={(e) => set(+e.target.value)} />
      <em>{value}{unit}</em>
    </label>
  );
  return (
    <>
      <div>
        <h2>Title</h2>
        <p className="muted small">The big name beside the hero</p>
      </div>
      <input aria-label="Title text" value={words} maxLength={40} onChange={(e) => touch(setTyped)(e.target.value)} />
      <Popover className="hs-font" panel="hs-fonts" label={<><Type size={15} /> <span>{font?.name ?? "Reading the fonts…"}</span></>}>
        {(close) => (
          <>
            <FindBox label="Find a font" placeholder="Find a font" value={find} onChange={setFind} />
            <div className="pa-list">
              {!fonts.length && <p className="muted small">Reading the fonts on this computer. This can take a while…</p>}
              {list.map((f) => (
                <button key={f.path + f.index} className="pick-row" aria-pressed={same(f, font)} onClick={() => (touch(setFont)(f), close())}>
                  <span className="pick-tick">{same(f, font) && <Check size={15} />}</span>
                  <span>{f.name}</span>
                </button>
              ))}
            </div>
            <button onClick={() => void pickFont().then(close)}>From a file…</button>
          </>
        )}
      </Popover>
      <div className="ct">
        {slide("Size", size, touch(setSize), 25, 100, 1, 100, "%", "100% fills the space the game has for the title. Double-click for 100%.")}
        {slide("Height", height, touch(setHeight), 50, 250, 5, 100, "%", "Stretches the letters. Taller letters make a long name look bigger. Double-click for 100%.")}
        {slide("Spacing", spacing, touch(setSpacing), -10, 40, 1, 0, "", "Space between the letters. Double-click for none.")}
        <label className="ct-slide">
          <span>Color</span>
          <input type="color" value={color} onChange={(e) => touch(setColor)(e.target.value)} />
        </label>
      </div>
      {bad && <p className="vfx-err small">{bad}</p>}
      <div className="insp-acts">
        <button className="primary" disabled={!svg || !!busy} onClick={() => void onUse(svg).then(() => setTouched(false))}>
          {busy || "Use this title"}
        </button>
        {edited && (
          <button className="icon-btn" disabled={!!busy} title="Back to the original" aria-label="Back to the original" onClick={() => (setTouched(false), onReset())}>
            <Undo2 size={16} />
          </button>
        )}
        <button className="icon-btn" title="More" aria-label="More" aria-haspopup="menu" onClick={(e) => openMenu(e, [{ label: "Use an SVG file…", icon: FileUp, off: !!busy, run: () => void pickSvg() }])}>
          <MoreHorizontal size={16} />
        </button>
      </div>
      <p className="muted small">Seen in English, German, Czech, Indonesian, Thai and Japanese. Other languages show the hero's name instead: click it to change that too. Check that a font's license lets you share it in a mod.</p>
    </>
  );
}

function NameTool({ name, busy, edited, onSet }: { name: string; busy: boolean; edited: boolean; onSet: (name: string | null) => void }) {
  const [v, setV] = useState(name);
  return (
    <form
      className="hs-form"
      onSubmit={(e) => {
        e.preventDefault();
        onSet(v.trim());
      }}
    >
      <div>
        <h2>Name in lists</h2>
        <p className="muted small">Also used by search and sorting, in every language</p>
      </div>
      <input aria-label="Hero name" value={v} maxLength={40} onChange={(e) => setV(e.target.value)} />
      <div className="insp-acts">
        <button className="primary" disabled={busy || !v.trim() || v.trim() === name}>
          Rename
        </button>
        {edited && (
          <button type="button" className="icon-btn" disabled={busy} title="Back to the original" aria-label="Back to the original" onClick={() => onSet(null)}>
            <Undo2 size={16} />
          </button>
        )}
      </div>
      <p className="muted small">The big title is a picture: change that too. The game keeps all names in one file per language, so only one installed mod can rename heroes.</p>
    </form>
  );
}
