import { useEffect, useRef, useState } from "react";
import { call } from "../lib/call";
import { noted, wasCancelled } from "../lib/jobs";
import { useSaidHere } from "../lib/saidHere";
import { busyText, exportMod, extractMod, NO_ADDONS, putModTogether, tornNote, turnMod } from "../lib/library";
import { save as saveDialog } from "@tauri-apps/plugin-dialog";
import { Download, ExternalLink, FileArchive, FolderOpen, FolderOutput, FolderSearch, ImagePlus, Loader2, MoreHorizontal, Package, PackagePlus, Pencil, Play, Power, RefreshCw, Search, Sparkles, X } from "lucide-react";
import { openMenu, type MenuItem } from "../components/ContextMenu";
import { MOD_SITES, openSite } from "../components/SideTools";
import { safeName, toFolder, toVpk } from "../lib/extract";
import { pushStep } from "../lib/undo";

import { fileCount, fmtSize } from "../components/fileTypes";

/** `torn`: its files do not lie together; `ready` when Deadforge can say for certain what belongs to it. */
type Pak = { id: string; enabled: boolean; name: string; bytes: number; modified: number; torn?: { text: string; ready: boolean } };
type Info = { dir: string | null; paks: Pak[] };

/** What the user wrote about a mod. Kept on this computer, by file name. */
export type ModMeta = { title: string; author: string; license: string; thumb?: string; added: number };

const KEY = "dl.library";
function loadMeta(): Record<string, ModMeta> {
  try {
    const v = JSON.parse(localStorage.getItem(KEY) ?? "{}");
    return v && typeof v === "object" ? v : {};
  } catch {
    return {};
  }
}
function saveMeta(m: Record<string, ModMeta>) {
  try {
    localStorage.setItem(KEY, JSON.stringify(m));
  } catch {
    /* a thumbnail too big for storage: the rest still works this session */
  }
}

/** The name a mod has in the library (by its file in addons, e.g. `pak05_dir.vpk`). */
export function modTitle(id: string): string | undefined {
  return loadMeta()[id]?.title;
}
/** Name a mod in the library (used when packing). */
export function setModTitle(id: string, title: string) {
  const m = loadMeta();
  m[id] = { ...{ author: "", license: "", added: Date.now() }, ...m[id], title };
  saveMeta(m);
}

const LICENSES = ["All rights reserved", "Free to use, credit me", "CC BY 4.0", "CC BY-NC 4.0", "CC BY-SA 4.0", "CC0 (public domain)", "MIT"];

function ago(t: number) {
  const m = Math.round((Date.now() - t) / 60000);
  if (m < 1) return "just now";
  if (m < 60) return `${m} min ago`;
  const h = Math.round(m / 60);
  if (h < 24) return `${h} h ago`;
  const d = Math.round(h / 24);
  return d === 1 ? "yesterday" : `${d} days ago`;
}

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
      ok(c.toDataURL("image/jpeg", 0.85));
    };
    img.onerror = () => fail(new Error("That file isn't an image Deadforge can read."));
    img.src = url;
  });
}

const defaultTitle = (name: string) => "Mod " + name.replace(/_dir\.vpk$/i, "");

export default function Library({ active, openVpk }: { active: boolean; openVpk: (path: string) => void }) {
  const [info, setInfo] = useState<Info | null>(null);
  const [meta, setMeta] = useState<Record<string, ModMeta>>(loadMeta);
  const [editing, setEditing] = useState<string | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const [note, setNote] = useState<string | null>(null);
  const said = useSaidHere(active);
  useEffect(() => {
    said.showing("export", err);
  }, [err]);
  const [find, setFind] = useState("");
  const [starting, setStarting] = useState(false);

  const scan = (): Promise<unknown> => {
    let game: string | null = null;
    try {
      game = localStorage.getItem("dl.gameVpk");
    } catch {
      /* none */
    }
    return call("library_scan", { gameVpk: game })
      .then((i) => {
        setInfo(i);
        // New VPKs join the library on their own.
        setMeta((m) => {
          const next = { ...m };
          let changed = false;
          for (const p of i.paks) {
            if (!next[p.id]) {
              next[p.id] = { title: defaultTitle(p.name), author: "", license: "", added: Date.now() };
              changed = true;
            }
          }
          if (changed) saveMeta(next);
          return changed ? next : m;
        });
      })
      .catch((e) => setErr(String(e)));
  };
  useEffect(() => {
    if (active) {
      setMeta(loadMeta());
      void scan();
    }
  }, [active]);

  const [busy, setBusy] = useState<{ id: string; what: Parameters<typeof busyText>[0] } | null>(null);
  /** The torn mod the message is about: it offers the repair. */
  const [mend, setMend] = useState<string | null>(null);
  /** Says so and answers true when the mod can't be extracted as it lies. */
  const refuseTorn = (p: Pak) => {
    const why = tornNote(p.torn);
    if (!why) return false;
    setNote(null);
    setErr(why);
    setMend(p.torn?.ready ? p.id : null);
    return true;
  };

  async function exportZip(p: Pak, title: string) {
    const base = (title || p.name.replace(/_dir\.vpk$/i, "")).replace(/[\\/:*?"<>|]+/g, "_");
    const out = await saveDialog({ title: "Export for Deadlock Mod Manager", defaultPath: `${base}.zip`, filters: [{ name: "Zip", extensions: ["zip"] }] });
    if (!out) return;
    setBusy({ id: p.id, what: "export" });
    setErr(null);
    try {
      const bytes = await exportMod(info, p.id, out);
      setNote(`Exported ${out} (${fmtSize(bytes)}). In Deadlock Mod Manager: Add Local Mod and drop it in.`);
    } catch (e) {
      if (wasCancelled(e)) {
        noted("export", "cancelled", e);
        setNote("Export cancelled.");
      } else {
        said.ended("export", e);
        setErr(String(e));
      }
    } finally {
      setBusy(null);
    }
  }
  /** Unpack a mod, files and all, into a folder named after it. */
  const extract = async (p: Pak, title: string) => {
    if (refuseTorn(p)) return;
    await toFolder((outDir) =>
      extractMod(info, p.id, outDir, safeName(title || p.name.replace(/_dir\.vpk$/i, ""))).then((r) => `Extracted ${fileCount(r.files)} to ${r.path}`),
    );
  };
  const menuFor = (e: React.MouseEvent, p: Pak, title: string) => {
    const dir = info?.dir;
    if (!dir) return;
    const items: MenuItem[] = [
      { title: title || p.name },
      { label: "Open in Deadforge", icon: FolderOpen, run: () => openVpk(pathOf(p)) },
      { label: "Extract…", icon: FolderOutput, run: () => void extract(p, title) },
      { label: "Extract to VPK…", icon: PackagePlus, run: () => void (refuseTorn(p) || toVpk(title || p.name, (output) => call("library_vpk", { dir, id: p.id, output }))) },
      { label: "Export for Mod Manager (.zip)…", icon: FileArchive, run: () => void exportZip(p, title) },
      "line",
      { label: p.enabled ? "Turn off" : "Turn on", icon: Power, run: () => void toggle(p) },
      { label: "Edit name and details", icon: Pencil, run: () => setEditing(p.id) },
      { label: "Show in Explorer", icon: FolderSearch, run: () => void call("library_reveal", { dir, id: p.id }).catch((er) => setErr(String(er))) },
    ];
    openMenu(e, items);
  };
  const flip = useRef<(id: string, enable: boolean) => Promise<string | null>>(async () => null);
  const toggle = async (p: Pak) => {
    const id = await flip.current(p.id, !p.enabled);
    if (!id) return;
    // Ctrl+Z puts the mod back the way it was.
    let now = id;
    const turn = (on: boolean) => void flip.current(now, on).then((x) => x && (now = x));
    pushStep({ label: p.enabled ? "turn a mod off" : "turn a mod on", owner: flip, undo: () => turn(p.enabled), redo: () => turn(!p.enabled) });
  };
  flip.current = async (was: string, enable: boolean) => {
    setBusy({ id: was, what: enable ? "on" : "off" });
    setErr(null);
    setNote(null);
    try {
      const { id, moved } = await turnMod(info, was, enable);
      setNote(moved);
      // The file moved: its name and thumbnail move with it.
      setMeta((m) => {
        const next = { ...m };
        if (next[was] && id !== was) {
          next[id] = next[was];
          delete next[was];
        }
        saveMeta(next);
        return next;
      });
      // The switch shows the new place only once the folder was read.
      await scan();
      return id;
    } catch (e) {
      setErr(String(e));
      // It may be torn since the last look.
      await scan();
      return null;
    } finally {
      setBusy(null);
    }
  };
  async function putTogether(p: Pak) {
    setBusy({ id: p.id, what: "together" });
    setErr(null);
    setNote(null);
    try {
      setNote(await putModTogether(info, p.id));
    } catch (e) {
      setErr(String(e));
    } finally {
      await scan();
      setBusy(null);
    }
  }

  const update = (name: string, patch: Partial<ModMeta>) =>
    setMeta((m) => {
      const next = { ...m, [name]: { ...m[name], ...patch } };
      saveMeta(next);
      return next;
    });

  const all = info?.paks ?? [];
  const q = find.trim().toLowerCase();
  const paks = q ? all.filter((p) => `${meta[p.id]?.title ?? ""} ${meta[p.id]?.author ?? ""} ${p.name}`.toLowerCase().includes(q)) : all;
  const newest = all.find((p) => p.enabled);
  const pathOf = (p: Pak) => `${info?.dir}\\${p.id.replace("/", "\\")}`;
  const on = all.filter((p) => p.enabled).length;

  return (
    <div className="library">
      <div className="lib-head">
        <div>
          <h1>Mod Library</h1>
          <p className="muted">
            Every mod in your game's addons folder, newest first. The switch turns a mod on or off for the game. Right click a mod to extract it. Names, thumbnails, authors
            and licenses are only shown here: the files keep their names.
          </p>
        </div>
        <div className="lib-head-actions">
          <label className="search-box lib-find">
            <Search size={14} />
            <input placeholder="Find a mod" value={find} onChange={(e) => setFind(e.target.value)} />
          </label>
          <button
            className="lib-more"
            title="Sites with mods to download"
            onClick={(e) => openMenu(e, [{ title: "Looking for mods?" }, ...MOD_SITES.map((s) => ({ label: `${s.name} (${s.url})`, icon: ExternalLink, run: () => void openSite(s.id) }))])}
          >
            <ExternalLink size={14} /> Looking for mods?
          </button>
          <button onClick={() => void scan()}>
            <RefreshCw size={14} /> Refresh
          </button>
          <button
            className="primary"
            disabled={starting}
            title="Starts Deadlock through Steam with the mods that are on"
            onClick={async () => {
              setStarting(true);
              setErr(null);
              try {
                const started = await call("start_game");
                setNote(started ? "Starting Deadlock through Steam…" : "Deadlock is already running. Mods that changed load the next time it starts.");
              } catch (e) {
                setErr(String(e));
              } finally {
                setTimeout(() => setStarting(false), 4000);
              }
            }}
          >
            <Play size={14} /> {starting ? "Starting…" : "Start Deadlock"}
          </button>
        </div>
      </div>
      {(err || note) && (
        <div className="lib-told">
          {err && (
            <div className="banner bad">
              {err}
              {all.some((p) => p.id === mend && p.torn?.ready) && err === tornNote(all.find((p) => p.id === mend)?.torn) && (
                <button className="primary" disabled={!!busy} onClick={() => void putTogether(all.find((p) => p.id === mend)!)}>
                  Put it together
                </button>
              )}
            </div>
          )}
          {note && <div className="banner">{note}</div>}
        </div>
      )}
      {info && !info.dir && err !== NO_ADDONS && <div className="banner">{NO_ADDONS}</div>}
      {info?.dir && (
        <div className="muted small">
          <span className="mono">{info.dir}</span> · {on} on, {all.length - on} off. Turned-off mods wait in the <span className="mono">_disabled</span> folder
          inside addons, so the game skips them.
        </div>
      )}
      {!info && !err && (
        <p className="muted" role="status">
          <Loader2 size={13} className="spin" /> Reading the mods in your addons folder…
        </p>
      )}
      {info?.dir && all.length === 0 && <p className="muted">No mods in the addons folder yet. Use Test in game on any page to add one.</p>}

      <div className="lib-grid">
        {paks.map((p) => {
          const m = meta[p.id] ?? { title: defaultTitle(p.name), author: "", license: "", added: 0 };
          return (
            <ModCard
              key={p.id}
              pak={p}
              meta={m}
              newest={p === newest}
              editing={editing === p.id}
              onEdit={() => setEditing(editing === p.id ? null : p.id)}
              onChange={(patch) => update(p.id, patch)}
              onToggle={() => toggle(p)}
              busy={busy?.id === p.id ? busyText(busy.what) : null}
              onPutTogether={() => void putTogether(p)}
              onOpen={() => openVpk(pathOf(p))}
              onExtract={() => void extract(p, m.title)}
              onMenu={(e) => menuFor(e, p, m.title)}
              onError={setErr}
            />
          );
        })}
      </div>
    </div>
  );
}

function ModCard({
  pak,
  meta,
  newest,
  editing,
  onEdit,
  onChange,
  onOpen,
  onExtract,
  onMenu,
  onError,
  onToggle,
  onPutTogether,
  busy,
}: {
  pak: Pak;
  meta: ModMeta;
  newest: boolean;
  editing: boolean;
  onEdit: () => void;
  onChange: (p: Partial<ModMeta>) => void;
  onOpen: () => void;
  onExtract: () => void;
  onMenu: (e: React.MouseEvent) => void;
  onError: (e: string) => void;
  onToggle: () => void;
  onPutTogether: () => void;
  /** What is being done to it. */
  busy: string | null;
}) {
  const file = useRef<HTMLInputElement>(null);
  const pick = () => file.current?.click();
  const custom = meta.license && !LICENSES.includes(meta.license);
  return (
    <div className={"mod-card" + (newest ? " newest" : "") + (pak.enabled ? "" : " off")} onContextMenu={onMenu}>
      <button className="mod-thumb" onClick={pick} title="Choose a thumbnail">
        {meta.thumb ? (
          <img src={meta.thumb} alt="" />
        ) : (
          <span className="mod-thumb-empty">
            <ImagePlus size={22} />
            Add thumbnail
          </span>
        )}
        {!pak.enabled && <span className="mod-badge off">Off</span>}
        {newest && (
          <span className="mod-badge">
            <Sparkles size={12} /> Newest
          </span>
        )}
      </button>
      <input
        ref={file}
        type="file"
        accept="image/*"
        hidden
        onChange={(e) => {
          const f = e.target.files?.[0];
          e.target.value = "";
          if (f) toThumb(f).then((thumb) => onChange({ thumb }), (er) => onError(String(er.message ?? er)));
        }}
      />
      <div className="mod-body">
        {editing ? (
          <div className="mod-form">
            <label>
              Name
              <input value={meta.title} onChange={(e) => onChange({ title: e.target.value })} autoFocus />
            </label>
            <label>
              Author
              <input value={meta.author} placeholder="Who made it" onChange={(e) => onChange({ author: e.target.value })} />
            </label>
            <label>
              License
              <select
                value={custom ? "__custom" : meta.license}
                onChange={(e) => onChange({ license: e.target.value === "__custom" ? " " : e.target.value })}
              >
                <option value="">None set</option>
                {LICENSES.map((l) => (
                  <option key={l}>{l}</option>
                ))}
                <option value="__custom">Other…</option>
              </select>
            </label>
            {custom && (
              <label>
                Your license
                <input value={meta.license.trim()} onChange={(e) => onChange({ license: e.target.value || " " })} />
              </label>
            )}
            <div className="mod-actions">
              {meta.thumb && (
                <button className="ghost" onClick={() => onChange({ thumb: undefined })}>
                  <X size={14} /> Remove thumbnail
                </button>
              )}
              <button className="primary" onClick={onEdit}>
                Done
              </button>
            </div>
          </div>
        ) : (
          <>
            <div className="mod-title-row">
              <div className="mod-title">{meta.title || pak.name}</div>
              <button
                className={"switch" + (pak.enabled ? " on" : "")}
                role="switch"
                aria-checked={pak.enabled}
                disabled={!!busy}
                title={pak.enabled ? "On: the game loads this mod. Click to turn it off." : "Off: the game skips this mod. Click to turn it on."}
                onClick={onToggle}
              />
            </div>
            <div className="mod-sub">
              {meta.author ? <>by {meta.author}</> : <span className="muted">No author</span>}
              {meta.license.trim() && <span className="tag">{meta.license.trim()}</span>}
            </div>
            <div className="mod-file muted small">
              <Package size={12} /> {pak.name} · {fmtSize(pak.bytes)} · {ago(pak.modified)}
            </div>
            {busy && (
              <div className="mod-busy small" role="status">
                <Loader2 size={13} className="spin" /> {busy}
              </div>
            )}
            {pak.torn && (
              <div className="mod-torn small">
                {pak.torn.text}
                {pak.torn.ready && (
                  <button className="primary" disabled={!!busy} onClick={onPutTogether}>
                    Put it together
                  </button>
                )}
              </div>
            )}
            <div className="mod-actions">
              <button className="mod-more" onClick={onEdit} title="Edit its name, author and picture" aria-label="Edit">
                <Pencil size={14} />
              </button>
              <button onClick={onOpen}>
                <FolderOpen size={14} /> Open
              </button>
              <button onClick={onExtract} title="Get the mod's files out into a folder">
                <Download size={14} /> Extract
              </button>
              <button className="mod-more" onClick={onMenu} title="More (or right click the mod)" aria-label="More">
                <MoreHorizontal size={15} />
              </button>
            </div>
          </>
        )}
      </div>
    </div>
  );
}
