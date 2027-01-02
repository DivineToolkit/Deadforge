import { useEffect, useMemo, useRef, useState } from "react";
import { save as saveDialog } from "@tauri-apps/plugin-dialog";
import { FileArchive, FolderOpen, FolderOutput, FolderSearch, ImagePlus, Loader2, MoreHorizontal, Package, PackagePlus, Play, Power, RefreshCw, Trash2, TriangleAlert, Undo2, X } from "lucide-react";
import { pickMods, scanMods, useAdded, useReading } from "../lib/addMods";
import { ask } from "../lib/ask";
import { call } from "../lib/call";
import type { LibraryPak, ModLooks } from "../lib/commands.gen";
import { safeName, toFolder, toVpk } from "../lib/extract";
import { heroCode, useHeroNames } from "../lib/heroes";
import { noted, wasCancelled } from "../lib/jobs";
import { busyText, exportMod, extractMod, NO_ADDONS, putModTogether, tornNote, turnMod } from "../lib/library";
import { ago, blank, clashText, cutText, guessName, isNamed, kindsOf, kindText, loadMeta, namesApart, saveMeta, type ModMeta } from "../lib/modNames";
import { grouped } from "../lib/numbers";
import { howOf, NOTHING, pick, reached, step, tick, type Picks } from "../lib/pick";
import { useSaidHere } from "../lib/saidHere";
import { toast } from "../lib/toast";
import { pushStep } from "../lib/undo";
import { openMenu, type MenuItem } from "../components/ContextMenu";
import { fmtSize } from "../components/fileTypes";
import FindBox from "../components/FindBox";
import HeroFace from "../components/HeroFace";
import { sites } from "../components/SideTools";
import "./images.css";
import "./library.css";

const LICENSES = ["All rights reserved", "Free to use, credit me", "CC BY 4.0", "CC BY-NC 4.0", "CC BY-SA 4.0", "CC0 (public domain)", "MIT"];

/** Shrink a picked image to a 16:9 thumbnail (keeps storage small). */
function toThumb(file: File): Promise<string> {
  return new Promise((ok, fail) => {
    const url = URL.createObjectURL(file);
    const img = new Image();
    img.onload = () => {
      const W = 480;
      const H = 270;
      const c = document.createElement("canvas");
      c.width = W;
      c.height = H;
      const g = c.getContext("2d")!;
      const s = Math.max(W / img.width, H / img.height);
      g.drawImage(img, (W - img.width * s) / 2, (H - img.height * s) / 2, img.width * s, img.height * s);
      URL.revokeObjectURL(url);
      ok(c.toDataURL("image/webp", 0.8));
    };
    img.onerror = () => fail("That file is no picture Deadforge can read.");
    img.src = url;
  });
}

type Show = "all" | "on" | "off";

export default function Library({ active, openVpk }: { active: boolean; openVpk: (path: string) => void }) {
  const [info, setInfo] = useState<{ dir: string | null; paks: LibraryPak[] } | null>(null);
  const [meta, setMeta] = useState<Record<string, ModMeta>>(loadMeta);
  const [looks, setLooks] = useState<Map<string, ModLooks>>(new Map());
  const [err, setErr] = useState<string | null>(null);
  const said = useSaidHere(active);
  useEffect(() => {
    said.showing("export", err);
  }, [err]);
  const [find, setFind] = useState("");
  const [show, setShow] = useState<Show>("all");
  const [sel, setSel] = useState<Picks>(NOTHING);
  const [busy, setBusy] = useState<{ ids: string[]; what: Parameters<typeof busyText>[0] } | null>(null);
  const [starting, setStarting] = useState(false);
  const names = useHeroNames();
  const reading = useReading();
  const added = useAdded();
  const list = useRef<HTMLDivElement>(null);

  const scan = (): Promise<unknown> =>
    scanMods()
      .then((i) => {
        setInfo(i);
        setErr((e) => (e === NO_ADDONS && i.dir ? null : e));
      })
      .catch((e) => setErr(String(e)));
  useEffect(() => {
    if (!active) return;
    setMeta(loadMeta());
    void scan();
  }, [active]);
  // Mods that were just added come up picked.
  const seen = useRef(added.at);
  useEffect(() => {
    if (added.at === seen.current) return;
    seen.current = added.at;
    setMeta(loadMeta());
    setFind("");
    setShow("all");
    setErr(added.refused.length ? added.refused.join("\n") : null);
    void scan().then(() => added.ids.length && setSel({ set: new Set(added.ids), at: added.ids[0] }));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [added]);

  // What is in them is read after the list is there.
  const asked = useRef("");
  const known = useMemo(() => Object.keys(names.game), [names]);
  useEffect(() => {
    if (!active || !info?.dir || !info.paks.length) return;
    const key = JSON.stringify([info.paks.map((p) => [p.id, p.modified, p.bytes]), known.length]);
    if (asked.current === key) return;
    asked.current = key;
    call("library_looks", { dir: info.dir, ids: info.paks.map((p) => p.id), known }).then(
      (l) => asked.current === key && setLooks(new Map(l.map((x) => [x.id, x]))),
      () => {},
    );
  }, [active, info, known]);

  const all = info?.paks ?? [];
  const titles = useMemo(() => namesApart((info?.paks ?? []).map((p) => p.id), (id) => (isNamed(id, meta[id]) ? meta[id].title : guessName(id, looks.get(id), names))), [info, meta, looks, names]);
  const titleOf = (id: string) => titles.get(id) ?? guessName(id, looks.get(id), names);
  const words = find.trim().toLowerCase().split(/\s+/).filter(Boolean);
  const paks = all.filter((p) => {
    if (show !== "all" && p.enabled !== (show === "on")) return false;
    const hay = [titleOf(p.id), meta[p.id]?.author, p.name, ...(looks.get(p.id)?.heroes ?? []).map((h) => names.shown[h] ?? h)].join(" ").toLowerCase();
    return words.every((w) => hay.includes(w));
  });
  const order = paks.map((p) => p.id);
  const picked = paks.filter((p) => sel.set.has(p.id));
  const one = picked.length === 1 ? picked[0] : null;
  const pathOf = (p: LibraryPak) => `${info?.dir}\\${p.id.replace("/", "\\")}`;
  const isBusy = (id: string) => (busy?.ids.includes(id) ? busy.what : null);

  /** Says so and answers true when the mod can't be extracted as it lies. */
  const refuseTorn = (p: LibraryPak) => {
    const why = tornNote(p.torn);
    if (!why) return false;
    setErr(why);
    setSel({ set: new Set([p.id]), at: p.id });
    return true;
  };
  async function exportZip(p: LibraryPak) {
    const out = await saveDialog({ title: "Export for Deadlock Mod Manager", defaultPath: `${safeName(titleOf(p.id))}.zip`, filters: [{ name: "Zip", extensions: ["zip"] }] });
    if (!out) return;
    setBusy({ ids: [p.id], what: "export" });
    setErr(null);
    try {
      const bytes = await exportMod(info, p.id, out);
      toast(`Exported ${out} (${fmtSize(bytes)}). In Deadlock Mod Manager: Add Local Mod and drop it in.`);
    } catch (e) {
      if (wasCancelled(e)) {
        noted("export", "cancelled", e);
        toast("Export cancelled.");
      } else {
        said.ended("export", e);
        setErr(String(e));
      }
    } finally {
      setBusy(null);
    }
  }
  /** Unpack a mod, files and all, into a folder named after it. */
  const extract = async (p: LibraryPak) => {
    if (refuseTorn(p)) return;
    await toFolder((outDir) => extractMod(info, p.id, outDir, safeName(titleOf(p.id))).then((r) => `Extracted ${grouped(r.files)} file${r.files === 1 ? "" : "s"} to ${r.path}`));
  };

  const flip = useRef<(ids: string[], enable: boolean) => Promise<string[]>>(async () => []);
  /** Turns mods on or off, one after the other; gives the library ids they have then. */
  flip.current = async (ids, enable) => {
    setBusy({ ids, what: enable ? "on" : "off" });
    setErr(null);
    const now: string[] = [];
    const moved = new Map<string, string>();
    let told = "";
    try {
      for (const was of ids) {
        const r = await turnMod(info, was, enable);
        now.push(r.id);
        moved.set(was, r.id);
        told = r.moved;
      }
    } catch (e) {
      setErr(String(e));
    }
    // The file moved: its name and picture move with it.
    const next = loadMeta();
    for (const [was, id] of moved)
      if (next[was] && id !== was) {
        next[id] = next[was];
        delete next[was];
      }
    saveMeta(next);
    setMeta(next);
    setSel((s) => ({ set: new Set([...s.set].map((id) => moved.get(id) ?? id)), at: s.at && (moved.get(s.at) ?? s.at) }));
    // The switch shows the new place only once the folder was read. It may be torn since the last look, too.
    await scan();
    setBusy(null);
    if (now.length) toast(now.length === 1 ? told : `Turned ${now.length} mods ${enable ? "on" : "off"}.`);
    return now;
  };
  const turn = async (which: LibraryPak[], enable: boolean) => {
    const ids = which.filter((p) => p.enabled !== enable).map((p) => p.id);
    if (!ids.length || busy) return;
    let now = await flip.current(ids, enable);
    if (!now.length) return;
    // Ctrl+Z puts the mods back the way they were.
    const back = (on: boolean) => void flip.current(now, on).then((x) => x.length && (now = x));
    const what = now.length === 1 ? "a mod" : `${now.length} mods`;
    pushStep({ label: `turn ${what} ${enable ? "on" : "off"}`, owner: flip, undo: () => back(!enable), redo: () => back(enable) });
  };
  async function putTogether(p: LibraryPak) {
    setBusy({ ids: [p.id], what: "together" });
    setErr(null);
    try {
      toast(await putModTogether(info, p.id));
    } catch (e) {
      setErr(String(e));
    } finally {
      await scan();
      setBusy(null);
    }
  }
  async function remove(which: LibraryPak[]) {
    if (!which.length || busy || !info?.dir) return;
    const what = which.length === 1 ? titleOf(which[0].id) : `${which.length} mods`;
    const yes = await ask({
      title: `Remove ${what}?`,
      text: which.length === 1 ? "Its file goes to the Recycle Bin. To only keep it out of the game, turn it off." : "Their files go to the Recycle Bin. To only keep them out of the game, turn them off.",
      choices: [
        { id: "yes", label: "Remove", primary: true },
        { id: "no", label: "Cancel" },
      ],
    });
    if (yes !== "yes") return;
    setErr(null);
    setBusy({ ids: which.map((p) => p.id), what: "gone" });
    const gone: string[] = [];
    try {
      for (const p of which) {
        await call("library_remove", { dir: info.dir, id: p.id });
        gone.push(p.id);
      }
    } catch (e) {
      setErr(String(e));
    }
    const next = loadMeta();
    for (const id of gone) delete next[id];
    saveMeta(next);
    setMeta(next);
    setSel(NOTHING);
    await scan();
    setBusy(null);
    if (gone.length) toast(gone.length === 1 ? `Removed ${what}. It is in the Recycle Bin.` : `Removed ${gone.length} mods. They are in the Recycle Bin.`);
  }

  const itemsFor = (which: LibraryPak[]): MenuItem[] => {
    const dir = info!.dir!;
    const p = which[0];
    if (which.length > 1)
      return [
        { title: `${which.length} mods` },
        { label: "Turn on", icon: Power, off: which.every((x) => x.enabled), run: () => void turn(which, true) },
        { label: "Turn off", icon: Power, off: which.every((x) => !x.enabled), run: () => void turn(which, false) },
        "line",
        { label: "Remove…", icon: Trash2, keys: "Del", danger: true, run: () => void remove(which) },
      ];
    return [
      { title: titleOf(p.id) },
      { label: "Open in Deadforge", icon: FolderOpen, keys: "Enter", run: () => openVpk(pathOf(p)) },
      { label: p.enabled ? "Turn off" : "Turn on", icon: Power, keys: "Space", run: () => void turn([p], !p.enabled) },
      "line",
      { label: "Extract to a folder…", icon: FolderOutput, run: () => void extract(p) },
      { label: "Save a copy as a VPK…", icon: PackagePlus, run: () => void (refuseTorn(p) || toVpk(titleOf(p.id), (output) => call("library_vpk", { dir, id: p.id, output }))) },
      { label: "Export for Mod Manager (.zip)…", icon: FileArchive, run: () => void exportZip(p) },
      { label: "Show in Explorer", icon: FolderSearch, run: () => void call("library_reveal", { dir, id: p.id }).catch((e) => setErr(String(e))) },
      "line",
      { label: "Remove…", icon: Trash2, keys: "Del", danger: true, run: () => void remove([p]) },
    ];
  };
  const menuFor = (e: React.MouseEvent, p: LibraryPak) => {
    const which = sel.set.has(p.id) ? picked : [p];
    if (!sel.set.has(p.id)) setSel({ set: new Set([p.id]), at: p.id });
    openMenu(e, itemsFor(which));
  };
  const update = (id: string, patch: Partial<ModMeta>) => {
    const next = loadMeta();
    next[id] = { ...blank(id), ...meta[id], ...patch };
    if (!saveMeta(next)) toast("There is no more room to keep names and pictures on this computer. This change is lost when you close Deadforge.");
    setMeta(next);
  };
  const start = async () => {
    setStarting(true);
    setErr(null);
    try {
      toast((await call("start_game")) ? "Starting Deadlock through Steam…" : "Deadlock is already running. Mods that changed load the next time it starts.");
    } catch (e) {
      setErr(String(e));
    } finally {
      setTimeout(() => setStarting(false), 4000);
    }
  };
  const keys = (e: React.KeyboardEvent) => {
    if ((e.target as HTMLElement).closest("input, select, button")) return;
    const move = { ArrowDown: 1, ArrowUp: -1, Home: -1e6, End: 1e6 }[e.key];
    if (move) {
      const to = step(order, reached(sel, order, e.shiftKey), move);
      if (to) {
        setSel((s) => pick(s, order, to, { shift: e.shiftKey }));
        list.current?.querySelector(`[data-id="${CSS.escape(to)}"]`)?.scrollIntoView({ block: "nearest" });
      }
    } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "a") setSel({ set: new Set(order), at: order[0] ?? null });
    else if (e.key === "Escape") setSel(NOTHING);
    else if (e.key === "Delete") void remove(picked);
    else if (e.key === " " && picked.length) void turn(picked, !picked.every((p) => p.enabled));
    else if (e.key === "Enter" && one) openVpk(pathOf(one));
    else return;
    e.preventDefault();
  };

  const newest = all[0];
  const count = { all: all.length, on: all.filter((p) => p.enabled).length, off: all.filter((p) => !p.enabled).length };
  return (
    <div className="ip lib">
      <div className="ip-main">
        <div className="ip-top">
          <FindBox shortcut label="Search mods" placeholder="Search mods" value={find} onChange={setFind} />
          <div className="seg" role="group" aria-label="Which mods to show">
            {(["all", "on", "off"] as const).map((s) => (
              <button key={s} className={show === s ? "on" : ""} aria-pressed={show === s} onClick={() => setShow(s)}>
                {{ all: "All", on: "On", off: "Off" }[s]} <span className="muted">{count[s]}</span>
              </button>
            ))}
          </div>
          <button className="lib-btn" disabled={starting} title="Starts Deadlock through Steam with the mods that are on" onClick={() => void start()}>
            <Play size={15} /> <span>{starting ? "Starting…" : "Start Deadlock"}</span>
          </button>
          <button className="primary lib-btn" disabled={!!reading} title="Put a .vpk or .zip you downloaded into the game. You can also drop it anywhere on the window." onClick={() => void pickMods()}>
            <PackagePlus size={15} /> <span>Add mods…</span>
          </button>
          <button
            className="icon-btn"
            title="More"
            aria-label="More"
            aria-haspopup="menu"
            onClick={(e) =>
              openMenu(e, [
                { label: "Read the folder again", icon: RefreshCw, run: () => void scan() },
                ...(newest ? ([{ label: "Show the addons folder", icon: FolderSearch, run: () => void call("library_reveal", { dir: info!.dir!, id: newest.id }).catch((er) => setErr(String(er))) }] as MenuItem[]) : []),
                "line",
                ...sites(),
              ])
            }
          >
            <MoreHorizontal size={16} />
          </button>
        </div>
        {reading && (
          <div className="lib-note" role="status">
            <Loader2 size={15} className="spin" /> <span>Reading {reading.name}… {Math.round(reading.part * 100)}%</span>
          </div>
        )}
        {(err || (info && !info.dir)) && (
          <div className="lib-note bad" role="alert">
            <TriangleAlert size={15} /> <span>{err ?? NO_ADDONS}</span>
            {err && (
              <button className="icon-btn" title="Close" aria-label="Close" onClick={() => setErr(null)}>
                <X size={15} />
              </button>
            )}
          </div>
        )}
        <div className="lib-list" ref={list} tabIndex={0} role="listbox" aria-multiselectable aria-label="Mods" onKeyDown={keys} onClick={(e) => e.target === e.currentTarget && setSel(NOTHING)}>
          {!info && !err && (
            <p className="muted" role="status">
              <Loader2 size={13} className="spin" /> Reading the mods in your addons folder…
            </p>
          )}
          {info?.dir && !all.length && (
            <div className="lib-none">
              <PackagePlus size={30} strokeWidth={1.6} />
              <b>No mods yet</b>
              <p>Drop a .vpk or .zip anywhere on the window, or press Test in game on a mod you made.</p>
              <button className="primary" onClick={() => void pickMods()}>
                Add mods…
              </button>
            </div>
          )}
          {all.length > 0 && !paks.length && (
            <div className="lib-none">
              <p>{find ? "No mod has that name." : show === "on" ? "No mod is on." : "No mod is off."}</p>
              <button onClick={() => (setFind(""), setShow("all"))}>Show all mods</button>
            </div>
          )}
          {paks.map((p) => {
            const l = looks.get(p.id);
            const doing = isBusy(p.id);
            const warn = p.torn?.text ?? cutText(l) ?? (p.enabled ? clashText(l, titleOf) : null);
            return (
              <div
                key={p.id}
                data-id={p.id}
                role="option"
                aria-selected={sel.set.has(p.id)}
                className={"lib-row" + (sel.set.has(p.id) ? " on" : "") + (p.enabled ? "" : " off")}
                onClick={(e) => (list.current?.focus({ preventScroll: true }), setSel((s) => pick(s, order, p.id, howOf(e))))}
                onDoubleClick={() => openVpk(pathOf(p))}
                onContextMenu={(e) => menuFor(e, p)}
              >
                <input type="checkbox" tabIndex={-1} aria-label={`Pick ${titleOf(p.id)}`} checked={sel.set.has(p.id)} onChange={() => {}} onClick={(e) => (e.stopPropagation(), setSel((s) => tick(s, order, p.id, howOf(e))))} />
                <Pic meta={meta[p.id]} looks={l} />
                <div className="lib-name">
                  <b>{titleOf(p.id)}</b>
                  <span>
                    {doing ? (
                      <>
                        <Loader2 size={12} className="spin" /> {SHORT[doing]}
                      </>
                    ) : (
                      [meta[p.id]?.author && `by ${meta[p.id].author}`, l && kindsOf(l).slice(0, 2).map(kindText).join(", ")].filter(Boolean).join(" · ") || " "
                    )}
                  </span>
                </div>
                {warn && (
                  <span className="lib-warn" title={warn}>
                    <TriangleAlert size={15} aria-label={warn} />
                  </span>
                )}
                <span className="lib-when">{ago(p.modified)}</span>
                <span className="lib-size">{fmtSize(p.bytes)}</span>
                <button
                  className={"switch" + (p.enabled ? " on" : "")}
                  role="switch"
                  aria-checked={p.enabled}
                  aria-label={`${titleOf(p.id)} is ${p.enabled ? "on" : "off"}`}
                  disabled={!!busy}
                  title={p.enabled ? "On: the game loads this mod" : "Off: the game skips this mod"}
                  onClick={(e) => (e.stopPropagation(), void turn([p], !p.enabled))}
                  onDoubleClick={(e) => e.stopPropagation()}
                />
                <button className="icon-btn lib-more" title="More" aria-label="More" aria-haspopup="menu" onDoubleClick={(e) => e.stopPropagation()} onClick={(e) => (e.stopPropagation(), menuFor(e, p))}>
                  <MoreHorizontal size={16} />
                </button>
              </div>
            );
          })}
        </div>
      </div>
      {one ? (
        <Details
          key={one.id}
          pak={one}
          title={titleOf(one.id)}
          named={isNamed(one.id, meta[one.id])}
          meta={meta[one.id] ?? blank(one.id)}
          looks={looks.get(one.id)}
          clash={cutText(looks.get(one.id)) ?? (one.enabled ? clashText(looks.get(one.id), titleOf) : null)}
          busy={!!busy}
          doing={isBusy(one.id)}
          onChange={(patch) => update(one.id, patch)}
          onOpen={() => openVpk(pathOf(one))}
          onTurn={() => void turn([one], !one.enabled)}
          onPutTogether={() => void putTogether(one)}
          onRemove={() => void remove([one])}
          onMenu={(e) => openMenu(e, itemsFor([one]))}
          onError={setErr}
        />
      ) : picked.length > 1 ? (
        <aside className="insp" aria-label="The picked mods">
          <div>
            <h2>{picked.length} mods</h2>
            <p className="muted small">{fmtSize(picked.reduce((n, p) => n + p.bytes, 0))} together</p>
          </div>
          <div className="lib-many">
            <button disabled={!!busy || picked.every((p) => p.enabled)} onClick={() => void turn(picked, true)}>
              <Power size={15} /> Turn on
            </button>
            <button disabled={!!busy || picked.every((p) => !p.enabled)} onClick={() => void turn(picked, false)}>
              <Power size={15} /> Turn off
            </button>
            <button className="danger-btn" disabled={!!busy} onClick={() => void remove(picked)}>
              <Trash2 size={15} /> Remove…
            </button>
          </div>
        </aside>
      ) : null}
    </div>
  );
}

const SHORT: Record<Parameters<typeof busyText>[0], string> = { on: "Turning it on…", off: "Turning it off…", together: "Putting it together…", export: "Writing the zip…", gone: "Removing it…" };

/** The picture of a mod: yours, else the heroes it changes. */
function Pic({ meta, looks }: { meta: ModMeta | undefined; looks: ModLooks | undefined }) {
  const names = useHeroNames();
  const heroes = [...new Set((looks?.heroes ?? []).map((h) => heroCode(h, names)))];
  return (
    <span className="lib-pic">
      {meta?.thumb ? <img src={meta.thumb} alt="" draggable={false} /> : heroes.length ? heroes.slice(0, 3).map((h) => <HeroFace key={h} hero={h} size={heroes.length > 1 ? 24 : 42} />) : <Package size={20} strokeWidth={1.6} />}
    </span>
  );
}

function Details({
  pak,
  title,
  named,
  meta,
  looks,
  clash,
  busy,
  doing,
  onChange,
  onOpen,
  onTurn,
  onPutTogether,
  onRemove,
  onMenu,
  onError,
}: {
  pak: LibraryPak;
  title: string;
  named: boolean;
  meta: ModMeta;
  looks: ModLooks | undefined;
  clash: string | null;
  busy: boolean;
  /** What is being done to it. */
  doing: Parameters<typeof busyText>[0] | null;
  onChange: (p: Partial<ModMeta>) => void;
  onOpen: () => void;
  onTurn: () => void;
  onPutTogether: () => void;
  onRemove: () => void;
  onMenu: (e: React.MouseEvent) => void;
  onError: (e: string) => void;
}) {
  const names = useHeroNames();
  const file = useRef<HTMLInputElement>(null);
  const [over, setOver] = useState(false);
  const custom = !!meta.license && !LICENSES.includes(meta.license);
  const setPic = (f: File | undefined) => f && toThumb(f).then((thumb) => onChange({ thumb }), (e) => onError(String(e)));
  return (
    <aside className="insp" aria-label="The picked mod">
      <div
        className={"insp-pic lib-big" + (over ? " drop" : "")}
        onDragOver={(e) => (e.preventDefault(), setOver(true))}
        onDragLeave={() => setOver(false)}
        onDrop={(e) => {
          e.preventDefault();
          setOver(false);
          setPic([...e.dataTransfer.files].find((f) => f.type.startsWith("image/")));
        }}
      >
        <button title="Choose a picture for this mod. Only you see it." onClick={() => file.current?.click()}>
          {meta.thumb ? (
            <img src={meta.thumb} alt="" />
          ) : (
            <span>
              <ImagePlus size={20} strokeWidth={1.7} /> Add a picture
            </span>
          )}
        </button>
        {meta.thumb && (
          <button className="icon-btn lib-unpic" title="Take the picture off" aria-label="Take the picture off" onClick={() => onChange({ thumb: undefined })}>
            <Undo2 size={15} />
          </button>
        )}
      </div>
      <input ref={file} type="file" accept="image/*" hidden onChange={(e) => (setPic(e.target.files?.[0]), (e.target.value = ""))} />
      <input className="lib-title" aria-label="Name" value={named ? meta.title : ""} placeholder={title} maxLength={80} onChange={(e) => onChange({ title: e.target.value })} />
      <div className="insp-acts">
        <button className="primary" onClick={onOpen}>
          <FolderOpen size={15} /> Open
        </button>
        <button className="icon-btn" disabled={busy} title="Remove…" aria-label="Remove…" onClick={onRemove}>
          <Trash2 size={16} />
        </button>
        <button className="icon-btn" title="More" aria-label="More" aria-haspopup="menu" onClick={onMenu}>
          <MoreHorizontal size={16} />
        </button>
      </div>
      {doing && (
        <p className="muted small" role="status">
          <Loader2 size={13} className="spin" /> {busyText(doing)}
        </p>
      )}
      {pak.torn && (
        <div className="lib-torn">
          {pak.torn.text}
          {pak.torn.ready && (
            <button className="primary" disabled={busy} onClick={onPutTogether}>
              Put it together
            </button>
          )}
        </div>
      )}
      {!pak.torn && clash && <div className="lib-torn">{clash}</div>}
      <div className="lib-facts">
        <span>In the game</span>
        <div className="lib-on">
          {pak.enabled ? "On" : "Off"}
          <button className={"switch" + (pak.enabled ? " on" : "")} role="switch" aria-checked={pak.enabled} aria-label="In the game" disabled={busy} onClick={onTurn} />
        </div>
        {!!looks?.heroes.length && (
          <>
            <span>{looks.heroes.length === 1 ? "Hero" : "Heroes"}</span>
            <div title={looks.heroes.map((h) => names.shown[h] ?? h).join(", ")}>
              {looks.heroes.slice(0, 3).map((h) => names.shown[h] ?? h).join(", ")}
              {looks.heroes.length > 3 && ` and ${looks.heroes.length - 3} more`}
            </div>
          </>
        )}
        {looks && (
          <>
            <span>Inside</span>
            <div>
              {kindsOf(looks).map((k) => (
                <div key={k.id}>{kindText(k)}</div>
              ))}
            </div>
          </>
        )}
        <span>File</span>
        <div>
          {pak.name}
          <br />
          {fmtSize(pak.bytes)}, {ago(pak.modified)}
        </div>
      </div>
      <label className="lib-field">
        Made by
        <input value={meta.author} placeholder="Who made it" onChange={(e) => onChange({ author: e.target.value })} />
      </label>
      <label className="lib-field">
        License
        <select value={custom ? "__custom" : meta.license} onChange={(e) => onChange({ license: e.target.value === "__custom" ? " " : e.target.value })}>
          <option value="">None set</option>
          {LICENSES.map((l) => (
            <option key={l}>{l}</option>
          ))}
          <option value="__custom">Other…</option>
        </select>
      </label>
      {custom && <input aria-label="Your license" placeholder="Your license" value={meta.license === " " ? "" : meta.license} onChange={(e) => onChange({ license: e.target.value || " " })} />}
      <p className="muted small">The name, picture and notes are only for you: the file stays as it is.</p>
    </aside>
  );
}
