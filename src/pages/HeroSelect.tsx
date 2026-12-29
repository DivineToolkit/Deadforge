import { useEffect, useMemo, useRef, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { FileUp, ImageUp, Type, Undo2 } from "lucide-react";
import { useExternalEdits } from "../lib/edits";
import { showError } from "../lib/call";
import type { Font, Hero, HeroText, Picture } from "../lib/commands.gen";
import { sizedTitle } from "../lib/titleSize";
import { editCall } from "../lib/editCall";
import { pickImage, recolorImages, replaceImages, stage } from "../lib/imageEdits";
import { heroLabel, rememberedHero, rememberHero, useHeroNames } from "../lib/heroes";
import { toast } from "../lib/toast";
import ColorTool, { adjusted, isAdj, NO_ADJ, type Adj } from "../components/ColorTool";
import GameTest from "../components/GameTest";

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

/** One hero's page of the game's select screen: click a part to change it. */
export default function HeroSelect({ active, epoch }: { active: boolean; epoch: number }) {
  const names = useHeroNames();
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
  // Otherwise the new picture has its own outline.
  const [oldShape, setOldShape] = useState(false);
  const [shot, setShot] = useState<string | null>(null);

  const fresh = () => setVer((v) => v + 1);
  const seen = useRef<number | null>(null);
  useEffect(() => {
    if (!active || seen.current === epoch) return;
    seen.current = epoch;
    setHeroes(null);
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
    for (const { path, role } of hero.pictures)
      editCall("preview_texture", { path, maxDim: role === "background" ? 1280 : 320 })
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
  const replace = (path: string, file: string, role = hero?.pictures.find((p) => p.path === path)?.role) =>
    run("Rebuilding…", async () => {
      const x = (await replaceImages([path], file, oldShape))[0];
      if (role === "ability" && x.transparent < 0.02) return "That picture has no see-through parts, so the game shows a solid square. Use a PNG with a transparent background.";
      const ratio = (a: number, b: number) => a / b;
      const bent = Math.abs(ratio(x.png_width, x.png_height) / ratio(x.width, x.height) - 1) > 0.05;
      return `Replaced.${bent ? ` Your picture is ${x.png_width}×${x.png_height}; it was stretched to ${x.width}×${x.height}.` : ""}`;
    });
  async function drop(e: React.DragEvent, to: Part) {
    e.preventDefault();
    setDropOn(null);
    const f = e.dataTransfer.files?.[0];
    if (!f) return;
    setPart(to);
    if (to === "title") return /\.svg$/i.test(f.name) ? void setTitle(await f.text()) : toast("The title takes an SVG file.");
    if (to !== "name") await stage(f).then((file) => replace(to, file), (er) => showError(er));
  }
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
    return x ? <img src={x} alt="" draggable={false} /> : <span className="muted small">…</span>;
  };

  const background = pic("background");
  const tile = pic("tile");
  const abilities = hero?.pictures.filter((p) => p.role === "ability") ?? [];
  const others = hero?.pictures.filter((p) => !["tile", "background", "ability"].includes(p.role)) ?? [];
  const changes = hero ? hero.pictures.filter((p) => edited.has(p.path)).length + Number(!!text?.title_edited) + Number(!!text?.name_edited) : 0;

  if (err) return <div className="ui-page"><p className="vfx-err">{err}</p></div>;
  if (!heroes) return <div className="ui-page"><p className="muted">Reading the heroes…</p></div>;
  if (!hero) return <div className="ui-page"><p className="muted">No heroes found. Link the game VPK in the VPK Browser.</p></div>;
  return (
    <div className="ui-page hs-page">
      <div className="hs-bar">
        <select aria-label="Hero" value={code} onChange={(e) => (setCode(e.target.value), rememberHero(e.target.value, names))}>
          {heroes.map((h) => (
            <option key={h.code} value={h.code}>
              {heroLabel(h.code, names)}
              {h.in_mod ? " · in your mod" : ""}
            </option>
          ))}
        </select>
        <span className="muted small">{changes ? `${changes} part${changes === 1 ? "" : "s"} changed` : "Click a part to change it, or drop a file on it."}</span>
      </div>
      <div className="ui-cols">
        <div className="hs-mid">
          <div className="hs-stage">
            {background ? <button {...bind(background.path, "Background")} className={bind(background.path, "").className + " hs-bg"}>{img(background)}</button> : <div className="hs-bg muted small">This hero has no background picture.</div>}
            <div className="hs-model">The 3D model stands here in the game</div>
            {tile && <button {...bind(tile.path, "Roster tile")} className={bind(tile.path, "").className + " hs-tile"}>{img(tile)}</button>}
            <button {...bind("name", "Name in lists")} className={bind("name", "").className + " hs-name"}>{text?.name ?? "…"}</button>
            {hero.titles.length > 0 && (
              <button {...bind("title", "Title")} className={bind("title", "").className + " hs-title"}>{text?.title ? <img src={svgUrl(text.title)} alt={text.name ?? ""} draggable={false} /> : "Reading the title…"}</button>
            )}
            <div className="hs-abilities">
              {abilities.map((p, i) => (
                <button key={p.path + i} {...bind(p.path, `Ability ${i + 1}`)}>{img(p)}</button>
              ))}
            </div>
          </div>
          <div className="sec-title">Also this hero's</div>
          <div className="hs-others">
            {others.map((p) => (
              <div key={p.path}>
                <button {...bind(p.path, ROLE[p.role])}>{img(p)}</button>
                <span className="small muted">{ROLE[p.role]}</span>
              </div>
            ))}
          </div>
        </div>
        <aside className="img-side">
          {part === "title" ? (
            <TitleTool key={code} name={text?.name ?? ""} busy={busy} edited={!!text?.title_edited} onUse={setTitle} onReset={() => void run("", () => editCall("texture_revert", { paths: hero.titles }))} />
          ) : part === "name" ? (
            <NameTool key={code + (text?.name ?? "")} name={text?.name ?? ""} busy={!!busy} edited={!!text?.name_edited} onSet={(name) => void run("Renaming…", () => editCall("hero_name_set", { code, name }).then(() => (name ? `Called ${name} in every language.` : "Back to the old name.")))} />
          ) : current ? (
            <>
              <div className="fd-name">{ROLE[current.role]}</div>
              {shown && <div className="muted small">{shown.source_width}×{shown.source_height} in the game. Use this shape to keep your picture from being stretched.</div>}
              {current.role === "ability" && <div className="muted small">The game draws this in one color: only the shape of the see-through parts counts.</div>}
              <div className="ui-acts">
                <button className="primary" disabled={!!busy} onClick={() => void pickImage().then((f) => (f ? replace(current.path, f) : undefined))}>
                  <ImageUp size={14} /> {busy || "Replace…"}
                </button>
                {edited.has(current.path) && (
                  <button disabled={!!busy} onClick={() => void run("", () => editCall("texture_revert", { paths: [current.path] }))}>
                    <Undo2 size={14} /> Original
                  </button>
                )}
              </div>
              <label className="small" title="For a picture without transparency of its own">
                <input type="checkbox" checked={oldShape} onChange={(e) => setOldShape(e.target.checked)} /> cut it to the old picture's outline
              </label>
              <ColorTool adj={adj} setAdj={setAdj} busy={!!busy} onApply={() => void run("Recoloring…", () => recolorImages([current.path], adj).then(() => { setAdj(NO_ADJ); return "Recolored."; }))} />
            </>
          ) : null}
          {edited.size > 0 && (
            <div className="fd-test">
              <div className="sec-title">Try it in game</div>
              <GameTest refresh={ver} bare />
            </div>
          )}
        </aside>
      </div>
    </div>
  );
}

function TitleTool({ name, busy, edited, onUse, onReset }: { name: string; busy: string; edited: boolean; onUse: (svg: string) => Promise<void>; onReset: () => void }) {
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
  useEffect(() => {
    void editCall("title_fonts").then((l) => {
      setFonts(l);
      setFont((f) => f ?? l.find((x) => x.name === "Impact") ?? l[0] ?? null);
    });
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
    if (typeof f === "string") setFont({ name: f.split(/[\\/]/).pop()!, path: f, index: 0 });
  }
  async function pickSvg() {
    const f = await open({ multiple: false, title: "Title picture", filters: [{ name: "SVG", extensions: ["svg"] }] });
    if (typeof f === "string") await editCall("svg_read", { path: f }).then(onUse, (e) => showError(e));
  }
  return (
    <>
      <div className="fd-name">Title</div>
      <div className="ui-acts">
        <button disabled={!!busy} onClick={() => void pickSvg()} title="Shapes only: turn text into outlines first">
          <FileUp size={14} /> Use an SVG…
        </button>
        {edited && (
          <button disabled={!!busy} onClick={onReset}>
            <Undo2 size={14} /> Original
          </button>
        )}
      </div>
      <div className="ui-color">
        <div className="sec-title">
          <Type size={13} /> Or write it
        </div>
        <div className="hs-draw">{svg ? <img src={svgUrl(svg)} alt={words} /> : <span className={"small " + (bad ? "vfx-err" : "muted")}>{bad || (fonts.length ? "Drawing your title…" : "Reading the fonts on this computer. This can take a while…")}</span>}</div>
        <input aria-label="Title text" value={words} maxLength={40} onChange={(e) => setTyped(e.target.value)} />
        <input aria-label="Find a font" placeholder="Find a font" value={find} onChange={(e) => setFind(e.target.value)} />
        <select aria-label="Font" size={6} value={font ? `${font.path}|${font.index}` : ""} onChange={(e) => setFont(fonts.find((f) => `${f.path}|${f.index}` === e.target.value) ?? null)}>
          {!fonts.length && <option disabled>Reading the fonts…</option>}
          {font && !fonts.includes(font) && <option value={`${font.path}|${font.index}`}>{font.name}</option>}
          {list.map((f) => (
            <option key={f.path + f.index} value={`${f.path}|${f.index}`}>
              {f.name}
            </option>
          ))}
        </select>
        <button className="ghost" onClick={() => void pickFont()}>Font file…</button>
        <label className="ui-slide" title="100% fills the space the game has for the title. Double-click for 100%.">
          <span>Size</span>
          <input type="range" min={25} max={100} value={size} onChange={(e) => setSize(+e.target.value)} onDoubleClick={() => setSize(100)} />
          <em>{size}%</em>
        </label>
        <label className="ui-slide" title="Stretches the letters. Taller letters make a long name look bigger. Double-click for 100%.">
          <span>Height</span>
          <input type="range" min={50} max={250} step={5} value={height} onChange={(e) => setHeight(+e.target.value)} onDoubleClick={() => setHeight(100)} />
          <em>{height}%</em>
        </label>
        <label className="ui-slide">
          <span>Spacing</span>
          <input type="range" min={-10} max={40} value={spacing} onChange={(e) => setSpacing(+e.target.value)} />
          <em>{spacing}</em>
        </label>
        <label className="ui-slide">
          <span>Color</span>
          <input type="color" value={color} onChange={(e) => setColor(e.target.value)} />
          <em />
        </label>
        <div className="ui-acts">
          <button className="primary" disabled={!svg || !!busy} onClick={() => void onUse(svg)}>
            {busy || "Use this title"}
          </button>
        </div>
        <p className="muted small">Players see this in English, German, Czech, Indonesian, Thai and Japanese. In other languages the game writes the hero's name, so change that too.</p>
        <p className="muted small">The game's own titles are white. Check that a font's license lets you share it in a mod.</p>
      </div>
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
        onSet(v);
      }}
    >
      <div className="fd-name">Name in lists</div>
      <input aria-label="Hero name" value={v} maxLength={40} onChange={(e) => setV(e.target.value)} />
      <div className="ui-acts">
        <button className="primary" disabled={busy || !v.trim() || v.trim() === name}>
          Rename
        </button>
        {edited && (
          <button type="button" disabled={busy} onClick={() => onSet(null)}>
            <Undo2 size={14} /> Original
          </button>
        )}
      </div>
      <p className="muted small">Changes the name, search and sorting in every language. The big title is a picture: change that too.</p>
      <p className="muted small">The game keeps all names in one file per language, so only one installed mod can rename heroes.</p>
    </form>
  );
}
