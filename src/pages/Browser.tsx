import { useCallback, useContext, useEffect, useRef, useState } from "react";
import { leaveMod, notifyEdits, offerSaved, useExternalEdits, undoLast } from "../lib/edits";
import { showError } from "../lib/call";
import { editCall } from "../lib/editCall";
import type { ModelEditInfo, TexCards } from "../lib/commands.gen";
import { afterPending } from "../lib/pending";
import { cardUndo, droppedHead, droppedText, type Dropped } from "../lib/dropped";
import { listen } from "../lib/listen";
import { open } from "@tauri-apps/plugin-dialog";
import FolderTree, { folderLabel } from "../components/FolderTree";
import { useHeroNames } from "../lib/heroes";
import { isStretched } from "../lib/shapeNote";
import { heroQuery } from "../lib/heroSearch";
import GameTest from "../components/GameTest";
import Preview from "../components/Preview";
import { fileCount, fileKind, fmtSize, KIND_ORDER } from "../components/fileTypes";
import ShaderToggle from "../components/ShaderToggle";
import { Boxes, Check, ImageUp, ChevronRight, Copy, Download, Droplet, Undo2, Folder, FolderOpen, LayoutGrid, Link2, List, Package, PackagePlus, Play, Search, SquareCheck, Unlink, X } from "lucide-react";
import FileThumb from "../components/FileThumb";
import { openMenu, type MenuItem } from "../components/ContextMenu";
import { filesToVpk, toFolder } from "../lib/extract";
import { noted, wasCancelled } from "../lib/jobs";
import { useSaidHere } from "../lib/saidHere";
import { OnPage } from "../lib/onPage";
import { latest, listReplies } from "../lib/latest";
import { reloadedText, withMoved, withOpened, type Opened, type Recent } from "../lib/recent";
import { toast } from "../lib/toast";
import { shortPath } from "../lib/shortPath";
import VpkOverview from "../components/VpkOverview";
import type { LayerInfo } from "../types";
import { grouped } from "../lib/numbers";

type EntryInfo = { path: string; size: number; ext: string; origin: "mod" | "game" };
type SearchResult = { total_files: number; matches: number; exts: Record<string, number>; rows: EntryInfo[]; layers: LayerInfo };

const GAME_KEY = "dl.gameVpk";
const saved = () => {
  try {
    return localStorage.getItem(GAME_KEY);
  } catch {
    return null;
  }
};
const remember = (p: string | null) => {
  try {
    if (p) localStorage.setItem(GAME_KEY, p);
  } catch {
    /* storage is optional */
  }
};
type DirResult = { folders: { name: string; file_count: number }[]; files: EntryInfo[] };

const baseName = (p: string) => p.slice(p.lastIndexOf("/") + 1);
const fileName = (p: string) => p.split(/[\\/]/).pop() ?? p;

export type { Opened, Recent };

/** VPKs opened before, newest first (kept in localStorage). */
const RECENT_KEY = "dl.recent";
export function recentVpks(): Recent[] {
  try {
    const v = JSON.parse(localStorage.getItem(RECENT_KEY) ?? "[]");
    return Array.isArray(v) ? v : [];
  } catch {
    return [];
  }
}
function setRecent(list: Recent[]) {
  try {
    localStorage.setItem(RECENT_KEY, JSON.stringify(list));
  } catch {
    /* storage is optional */
  }
}

/** Ask the browser to open a VPK: `path` opens that file, none shows the file picker. `n` makes each ask new. */
export type OpenRequest = { n: number; path?: string };

let player: HTMLAudioElement | null = null;
/** Play a sound from its tile (again = stop). */
function playSound(path: string) {
  const same = player && !player.paused && player.dataset.path === path;
  player?.pause();
  if (same) return;
  editCall("voice_audio", { clip: path })
    .then((b) => {
      const url = URL.createObjectURL(new Blob([b], { type: "audio/mpeg" }));
      player = new Audio(url);
      player.dataset.path = path;
      player.onended = () => URL.revokeObjectURL(url);
      return player.play();
    })
    .catch((e) => showError(e, "Can't play it"));
}

/** An extract writes all or nothing. */
const EXTRACT_CANCELLED = "Extract cancelled. Nothing was written.";

export default function Browser({ mod, onChanged, onMoved, onCounted, request }: { mod?: string; onChanged: (o: Opened) => void; onMoved: (path: string) => void; onCounted: (files: number, path: string | null) => void; request?: OpenRequest }) {
  // `mod` is one already open: the page starts from it when it is built again after a failure.
  const [vpkPath, setVpkPath] = useState<string | null>(mod ?? null);
  const [, setTotalFiles] = useState(0);
  const [layers, setLayers] = useState<LayerInfo | null>(null);
  const [query, setQuery] = useState("");
  const [search, setSearch] = useState<SearchResult | null>(null);
  const [dir, setDir] = useState("");
  const [listing, setListing] = useState<DirResult | null>(null);
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [focused, setFocused] = useState<EntryInfo | null>(null);
  const [status, setStatus] = useState("");
  const said = useSaidHere(useContext(OnPage));
  useEffect(() => {
    said.showing("extract", status);
  }, [status]);
  const [wide, setWide] = useState(false);
  const [kind, setKind] = useState<string | null>(null);
  const [view, setView] = useState<"list" | "grid">(() => (localStorage.getItem("df.browser.view") === "list" ? "list" : "grid"));
  const [tile, setTile] = useState(() => Number(localStorage.getItem("df.browser.tile")) || 140);
  const [sort, setSort] = useState<"name" | "size" | "type">("name");
  const [most, setMost] = useState(400); // files shown before "show more"
  const [samples, setSamples] = useState<Record<string, string[]>>({});
  const gridRef = useRef<HTMLDivElement>(null);
  const setViewSaved = (v: "list" | "grid") => {
    setView(v);
    localStorage.setItem("df.browser.view", v);
  };
  // Changed textures (path -> share see-through).
  const [texEdits, setTexEdits] = useState<Map<string, number>>(new Map());
  const [previewVer, setPreviewVer] = useState(0);
  // Every file changed in the mod, in lowercase.
  const [changed, setChanged] = useState<Set<string>>(new Set());
  // A replaced model is as large as the files that came in its place, which the listing does not count.
  const [swapped, setSwapped] = useState<Map<string, number>>(new Map());
  const sizeOf = (r: EntryInfo) => swapped.get(r.path) ?? r.size;
  const loadChanged = () => {
    void editCall("edited_paths")
      .then((l) => setChanged(new Set(l.map((p) => p.toLowerCase()))))
      .catch(() => {});
    void editCall("model_edits")
      .then((l) => setSwapped(new Map(l.map((e) => [e.target, e.bytes]))))
      .catch(() => {});
  };
  useEffect(() => {
    loadChanged();
    window.addEventListener("df-edits", loadChanged);
    return () => window.removeEventListener("df-edits", loadChanged);
  }, []);
  const isChanged = (path: string) => changed.has(path.toLowerCase());
  // Bumped when the opened file is another one: the folder tree starts over.
  const [reloads, setReloads] = useState(0);
  const loadTexEdits = useCallback(async () => {
    try {
      const l = await editCall("texture_edits");
      setTexEdits(new Map(l.map((e) => [e.path, e.transparent])));
    } catch {
      /* nothing open yet */
    }
  }, []);
  const heroNames = useHeroNames();
  // Show the game's own files next to the mod's (to replace things the mod does not have yet).
  const [gameFiles, setGameFiles] = useState(() => localStorage.getItem("df.browser.game") === "1");
  const dirRef = useRef(dir);
  dirRef.current = dir;
  const openedRef = useRef(vpkPath);
  openedRef.current = vpkPath;
  const gameRef = useRef(gameFiles);
  gameRef.current = gameFiles;
  const reqId = useRef(0);
  const listAsked = useRef(listReplies()).current;
  // Counts the folders shown: a folder that fails to open leaves the shown one loading.
  const listShown = useRef(latest()).current;
  // The folder last asked for, which may not be shown yet.
  const wanted = useRef(dir);
  // Bumped when an undo or a restore changed edits: the details card starts over.
  const [undoVer, setUndoVer] = useState(0);
  useExternalEdits(() => {
    void loadTexEdits();
    setPreviewVer((v) => v + 1);
    setUndoVer((v) => v + 1);
  });

  const gamePath = useRef<string | null | undefined>(null);
  gamePath.current = layers?.game_path;
  // The opened VPK was rewritten on disk (a Blender build, a pack) or the game was updated: show the new files.
  useEffect(() => {
    const un = listen<string>("vpk-changed", (e) => {
      // The shown folder is read again even while another one is being opened.
      const clicked = wanted.current;
      void loadDir(dirRef.current);
      if (clicked !== dirRef.current) void loadDir(clicked);
      setReloads((n) => n + 1);
      setPreviewVer((v) => v + 1);
      setUndoVer((v) => v + 1);
      // The mod may hold more or fewer files now.
      const counted = openedRef.current;
      void editCall("search_vpk", { query: "", game: false }).then((r) => {
        const { total_files, layers: now } = r as SearchResult;
        onCounted(total_files, counted);
        setLayers((l) => (l && openedRef.current === counted ? { ...l, mod_files: now.mod_files } : l));
      }, () => {});
      // No path: the app itself went back to the file under your changes.
      if (!e.payload) return;
      const text = reloadedText(e.payload, gamePath.current);
      setStatus(text);
      window.setTimeout(() => setStatus((s) => (s === text ? "" : s)), 3000);
    });
    return () => {
      void un.then((f) => f());
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // The open mod was turned off or on in the Library: it stays open where it is now, with its changes.
  const moved = useRef<(path: string) => void>(() => {});
  moved.current = (path) => {
    if (vpkPath) setRecent(withMoved(recentVpks(), vpkPath, path));
    setVpkPath(path);
    setLayers((l) => l && { ...l, mod_path: path });
    onMoved(path);
    notifyEdits();
  };
  useEffect(() => {
    const un = listen<string>("mod-moved", (e) => moved.current(e.payload));
    return () => void un.then((f) => f());
  }, []);

  const loadDir = useCallback(async (d: string) => {
    const request = listAsked();
    wanted.current = d;
    try {
      const list = (await editCall("list_dir", { dir: d, game: gameRef.current })) as DirResult;
      if (!request.apply(d === dirRef.current)) return;
      setListing(list);
      if (d !== dirRef.current) setFocused(null);
      setDir(d);
      dirRef.current = d;
      setKind(null);
      setMost(400);
      gridRef.current?.scrollTo(0, 0);
      setSamples({});
      const stillShown = listShown();
      editCall("dir_samples", { dir: d, game: gameRef.current })
        .then((x) => stillShown() && setSamples(x))
        .catch(() => {});
    } catch (e) {
      if (!request.latest()) return;
      wanted.current = dirRef.current;
      setStatus(`Error: ${e}`);
    }
  }, []);

  async function openVpk(path?: string) {
    const picked =
      path ??
      (await open({
        multiple: false,
        filters: [{ name: "Mod (.vpk, or an exported .zip)", extensions: ["vpk", "zip"] }],
      }));
    if (typeof picked !== "string") return;
    try {
      const leave = await leaveMod("open");
      if (leave === "stay") return;
      const discard = leave === "discard";
      setStatus("Opening…");
      // Prefer the game VPK picked last time; fall back to the backend's own search.
      const prev = saved();
      let r: SearchResult;
      try {
        r = (await editCall("open_vpk", { path: picked, gamePath: prev, discard })) as SearchResult;
      } catch (e) {
        if (!prev) throw e;
        r = (await editCall("open_vpk", { path: picked, discard })) as SearchResult;
      }
      if (r.layers.game_path) remember(r.layers.game_path);
      setLayers(r.layers);
      setVpkPath(picked);
      setReloads((n) => n + 1);
      loadChanged();
      setTotalFiles(r.total_files);
      setQuery("");
      setSearch(null);
      setSelected(new Set());
      setFocused(null);
      setTexEdits(new Map());
      await loadDir("");
      setStatus("");
      setRecent(withOpened(recentVpks(), picked, r.total_files, Date.now()));
      onChanged({ path: picked, files: r.total_files, game: r.layers.game_path });
      void offerSaved().catch((e) => showError(e));
    } catch (e) {
      setStatus(`Error: ${e}`);
      toast(`Could not open ${fileName(picked)}: ${e}`); // seen from every page
    }
  }

  /** Pick (or with `null`, remove) the game VPK under the opened one. */
  async function changeGameVpk(remove: boolean) {
    let picked: string | null = null;
    if (!remove) {
      const p = await open({
        multiple: false,
        title: "Pick the game's pak01_dir.vpk (game/citadel)",
        filters: [{ name: "VPK", extensions: ["vpk"] }],
      });
      if (typeof p !== "string") return;
      picked = p;
    }
    try {
      setStatus("Updating…");
      const r = (await afterPending(() => editCall("set_game_vpk", { path: picked }))) as SearchResult;
      if (picked) remember(picked);
      setLayers(r.layers);
      setReloads((n) => n + 1);
      setTotalFiles(r.total_files);
      setSearch(query.trim() ? await find(query, kind) : null);
      setFocused(null);
      await loadDir(dir);
      setStatus("");
      if (vpkPath) onChanged({ path: vpkPath, files: r.total_files, game: r.layers.game_path });
    } catch (e) {
      setStatus(`Error: ${e}`);
    }
  }

  useEffect(() => {
    if (vpkPath) void loadTexEdits();
  }, [vpkPath, loadTexEdits]);

  useEffect(() => {
    if (!mod) return;
    void (async () => {
      try {
        const r = (await editCall("search_vpk", { query: "", game: gameRef.current })) as SearchResult;
        setLayers(r.layers);
        setTotalFiles(r.total_files);
        loadChanged();
        await loadDir("");
      } catch (e) {
        setStatus(`Error: ${e}`);
      }
    })();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // Open asked for from the Home page.
  const lastReq = useRef(0);
  useEffect(() => {
    if (!request || request.n === lastReq.current) return;
    lastReq.current = request.n;
    void openVpk(request.path);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [request]);

  /** Files with every word of `q`; `only` = of one type. */
  const find = async (q: string, only: string | null) => {
    const byCode = heroQuery(q, heroNames);
    const search = async (exts?: string[]) => (await editCall("search_vpk", { query: q, also: byCode === q ? null : byCode, exts, game: gameRef.current })) as SearchResult;
    const all = await search();
    const exts = only ? Object.keys(all.exts).filter((x) => fileKind(x).id === only) : [];
    return exts.length ? search(exts) : all;
  };

  // Debounced global search. Empty query = back to folder view.
  useEffect(() => {
    if (!vpkPath) return;
    if (!query.trim()) {
      setSearch(null);
      return;
    }
    const id = ++reqId.current;
    const t = setTimeout(async () => {
      try {
        const r = await find(query, kind);
        if (id === reqId.current) setSearch(r);
      } catch (e) {
        setStatus(`Error: ${e}`);
      }
    }, 150);
    return () => clearTimeout(t);
  }, [query, kind, vpkPath, gameFiles, reloads, heroNames]);

  function toggle(path: string) {
    setSelected((prev) => {
      const next = new Set(prev);
      if (next.has(path)) next.delete(path);
      else next.add(path);
      return next;
    });
  }

  async function extractPaths(paths: string[]) {
    const out = await open({ directory: true, multiple: false });
    if (typeof out !== "string") return;
    try {
      setStatus("");
      const n = await editCall("extract_entries", { paths, outDir: out });
      setStatus(`Extracted ${n} file(s) to ${out}`);
    } catch (e) {
      if (!wasCancelled(e)) return said.ended("extract", e), setStatus(`Error: ${e}`);
      noted("extract", "cancelled", e);
      setStatus(EXTRACT_CANCELLED);
    }
  }

  const searching = query.trim() !== "";
  const allRows: EntryInfo[] = searching ? (search?.rows ?? []) : (listing?.files ?? []);
  // Types present here, for the filter chips.
  const kindCounts = new Map<string, number>();
  const count = (ext: string, n: number) => kindCounts.set(fileKind(ext).id, (kindCounts.get(fileKind(ext).id) ?? 0) + n);
  if (searching) for (const [ext, n] of Object.entries(search?.exts ?? {})) count(ext, n);
  else for (const r of allRows) count(r.ext, 1);
  const kinds = KIND_ORDER.filter((k) => kindCounts.has(k.id));
  const activeKind = kind && kindCounts.has(kind) ? kind : null;
  const unsorted = activeKind ? allRows.filter((r) => fileKind(r.ext).id === activeKind) : allRows;
  const sorted = sort === "name" ? unsorted : [...unsorted].sort((a, b) => (sort === "size" ? sizeOf(b) - sizeOf(a) : fileKind(a.ext).label.localeCompare(fileKind(b.ext).label) || a.path.localeCompare(b.path)));
  const rows = sorted.slice(0, most);
  const thumbVer = `${vpkPath}:${previewVer}`;
  const openModel = (path: string) => void editCall("open_viewer_window", { path }).catch((e) => showError(e));
  /** Right click on a file: it, or everything ticked when it is one of those. */
  const fileMenu = (e: React.MouseEvent, r: EntryInfo) => {
    const many = selected.has(r.path) && selected.size > 1;
    const paths = many ? [...selected] : [r.path];
    const what = many ? `${grouped(paths.length)} files` : baseName(r.path);
    if (!many) setFocused(r);
    const items: MenuItem[] = [
      { title: what },
      ...(!many && r.ext === "vmdl_c" ? [{ label: "Open in the model viewer", icon: Boxes, run: () => openModel(r.path) }] : []),
      ...(!many && r.ext === "vsnd_c" ? [{ label: "Play", icon: Play, run: () => playSound(r.path) }] : []),
      { label: many ? "Extract the ticked files…" : "Extract…", icon: Download, run: () => void extractPaths(paths) },
      { label: "Extract to VPK…", icon: PackagePlus, run: () => void filesToVpk(many ? "files" : baseName(r.path).replace(/\..*$/, ""), { paths }) },
      "line",
      { label: selected.has(r.path) ? "Untick" : "Tick", icon: SquareCheck, run: () => toggle(r.path) },
      { label: "Copy path", icon: Copy, run: () => void navigator.clipboard?.writeText(paths.join("\n")).then(() => toast("Copied")) },
    ];
    openMenu(e, items);
  };
  const folderMenu = (e: React.MouseEvent, name: string) => {
    const full = dir ? `${dir}/${name}` : name;
    openMenu(e, [
      { title: full },
      { label: "Open", icon: FolderOpen, run: () => void loadDir(full) },
      { label: "Extract folder…", icon: Download, run: () => void toFolder((out) => editCall("extract_folder", { dir: full, outDir: out, game: gameFiles }).then((n) => `Extracted ${fileCount(n)} to ${out}`)) },
      { label: "Extract folder to VPK…", icon: PackagePlus, run: () => void filesToVpk(name, { folders: [full], game: gameFiles }) },
      "line",
      { label: "Copy path", icon: Copy, run: () => void navigator.clipboard?.writeText(full).then(() => toast("Copied")) },
    ]);
  };
  /** Arrow keys walk the files, Space ticks, Enter opens, Backspace goes up. */
  const onKeys = (e: React.KeyboardEvent) => {
    if ((e.target as HTMLElement).tagName === "INPUT") return;
    if (e.key === "Backspace" && dir && !searching) {
      e.preventDefault();
      void loadDir(dir.split("/").slice(0, -1).join("/"));
      return;
    }
    const i = rows.findIndex((r) => r.path === focused?.path);
    const cols = view === "grid" && gridRef.current ? getComputedStyle(gridRef.current).gridTemplateColumns.split(" ").length : 1;
    const step: Record<string, number> = { ArrowRight: 1, ArrowLeft: -1, ArrowDown: cols, ArrowUp: -cols };
    if (e.key in step && rows.length) {
      e.preventDefault();
      const r = rows[Math.max(0, Math.min(rows.length - 1, i < 0 ? 0 : i + step[e.key]))];
      setFocused(r);
      gridRef.current?.querySelector(`[data-p="${CSS.escape(r.path)}"]`)?.scrollIntoView({ block: "nearest" });
    } else if (e.key === " " && i >= 0) {
      e.preventDefault();
      toggle(rows[i].path);
    } else if (e.key === "Enter" && i >= 0 && rows[i].ext === "vmdl_c") openModel(rows[i].path);
  };
  const crumbs = dir ? dir.split("/") : [];
  const folders = !searching && !activeKind ? (listing?.folders ?? []) : [];
  const allTicked = sorted.length > 0 && sorted.every((r) => selected.has(r.path));

  return (
    <div className="browser">
      <header className="toolbar">
        <button className={vpkPath ? "" : "primary"} onClick={() => openVpk()}>
          <FolderOpen size={15} /> {vpkPath ? "Open another…" : "Open VPK…"}
        </button>
        <label className="search-box">
          <Search size={15} />
          <input
            className="search"
            placeholder={vpkPath ? "Search every file path, e.g. vo/abrams or .vpcf_c" : "Open a VPK to search it"}
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            disabled={!vpkPath}
          />
          {query && (
            <button className="search-clear" onClick={() => setQuery("")} title="Clear search">
              <X size={14} />
            </button>
          )}
        </label>
      </header>
      {selected.size > 0 && (
        <div className="pick-bar">
          <b>{grouped(selected.size)} ticked</b>
          <button className="primary" onClick={() => extractPaths([...selected])} title="Copy the ticked files out to a folder">
            <Download size={15} /> Extract
          </button>
          <button onClick={() => filesToVpk("files", { paths: [...selected] })} title="Put the ticked files in a VPK of their own">
            <PackagePlus size={15} /> To VPK
          </button>
          <button className="ghost" onClick={() => setSelected(new Set())}>
            Clear
          </button>
        </div>
      )}

      {status && <div className={"banner" + (status.startsWith("Error") ? " bad" : status === EXTRACT_CANCELLED ? " muted" : "")}>{status}</div>}

      {!vpkPath && (
        <div className="empty-page">
          <div className="empty-card">
            <h1>Open a VPK to start</h1>
            <p>A VPK is the file a Deadlock mod (or the game itself) keeps its files in.</p>
            <ol className="how">
              <li>
                <b>Open your mod's VPK</b>, for example a <code>pakNN_dir.vpk</code> from <code>game/citadel/addons</code>. To edit
                the game's own lines and effects, open <code>game/citadel/pak01_dir.vpk</code>.
              </li>
              <li>
                <b>Edit</b> on the <b>Voicelines</b> or <b>Recolor</b> page.
              </li>
              <li>
                <b>Test in game</b>: both pages can pack your changes into the game and start Deadlock.
              </li>
            </ol>
            <button className="primary" onClick={() => openVpk()}>
              Open VPK…
            </button>
          </div>
        </div>
      )}

      {vpkPath && layers && (
        <div className="infobar">
          <span className="chip" title={vpkPath}>
            <Package size={13} /> <b>{fileName(vpkPath)}</b>
            <span className="muted">{fileCount(layers.mod_files)}</span>
          </span>
          {layers.game_path ? (
            <span
              className="chip ok"
              title={`${layers.game_path}
Used for your hero's voicelines, game effects and missing model textures. Only your mod's own files are listed here.`}
            >
              <Link2 size={13} /> Game files linked
            </span>
          ) : (
            <span className="chip warn" title="Needed to list your hero's voicelines and game effects when the VPK is a mod.">
              <Unlink size={13} /> No game VPK linked
            </span>
          )}
          <button className="small-btn" onClick={() => changeGameVpk(false)}>
            {layers.game_path ? "Change…" : "Link game VPK…"}
          </button>
          {layers.game_path && (
            <button className="small-btn ghost" onClick={() => changeGameVpk(true)}>
              Unlink
            </button>
          )}
        </div>
      )}

      {vpkPath && (
        <div className="panes">
          <aside className="tree">
            <FolderTree key={`${reloads} ${gameFiles ? "game" : "mod"}`} selected={dir} onSelect={loadDir} loadChildren={(d) => listDirFolders(d, gameFiles)} />
          </aside>

          <section className="files">
            <div className="crumbs">
              {searching ? (
                <span className="crumb-search">
                  <Search size={14} />
                  <span className="crumb-text">
                  {search ? grouped(search.matches) : "…"} result
                  {search?.matches === 1 ? "" : "s"} for <b>“{query.trim()}”</b>
                  {search && search.matches > search.rows.length && (
                    <span className="muted"> · first {grouped(search.rows.length)} shown</span>
                  )}
                  </span>
                </span>
              ) : (
                <>
                  <button className="crumb crumb-root" onClick={() => loadDir("")} title="All files">
                    <Package size={14} />
                  </button>
                  {crumbs.map((c, i) => (
                    <span key={i} className="crumb-step">
                      <ChevronRight size={13} className="crumb-sep" />
                      <button className="crumb" onClick={() => loadDir(crumbs.slice(0, i + 1).join("/"))}>
                        {c}
                      </button>
                    </span>
                  ))}
                </>
              )}
              <span className="view-tools">
                {(rows.some(r => r.ext === "vmdl_c") ||
                  (view === "grid" && folders.some(f => samples[f.name]?.some(path => path.endsWith(".vmdl_c"))))) &&
                  <ShaderToggle />}
        {vpkPath && (
          <label className="small game-toggle" title="Also list the game's own files, so you can replace things your mod does not have yet (like models/abilities/astro_explosive)">
            <input
              type="checkbox"
              checked={gameFiles}
              onChange={(e) => {
                const on = e.target.checked;
                gameRef.current = on;
                setGameFiles(on);
                localStorage.setItem("df.browser.game", on ? "1" : "0");
                void loadDir(dir);
              }}
            />{" "}
            Game files
          </label>
        )}
                <select className="view-sort" value={sort} onChange={(e) => setSort(e.target.value as typeof sort)} title="Sort by">
                  <option value="name">Name</option>
                  <option value="size">Biggest</option>
                  <option value="type">Type</option>
                </select>
                {view === "grid" && (
                  <input
                    type="range"
                    min={80}
                    max={280}
                    step={10}
                    value={tile}
                    title="Thumbnail size"
                    onChange={(e) => {
                      setTile(+e.target.value);
                      localStorage.setItem("df.browser.tile", e.target.value);
                    }}
                  />
                )}
              </span>
              <span className="view-toggle">
                <button className={view === "list" ? "on" : ""} onClick={() => setViewSaved("list")} title="List">
                  <List size={14} />
                </button>
                <button className={view === "grid" ? "on" : ""} onClick={() => setViewSaved("grid")} title="Grid with thumbnails">
                  <LayoutGrid size={14} />
                </button>
              </span>
            </div>

            {kinds.length > 1 && (
              <div className="kind-chips">
                <button className={"kchip" + (!activeKind ? " on" : "")} onClick={() => setKind(null)}>
                  All <span>{[...kindCounts.values()].reduce((a, b) => a + b, 0)}</span>
                </button>
                {kinds.map((k) => (
                  <button
                    key={k.id}
                    className={`kchip ft-${k.tone}` + (activeKind === k.id ? " on" : "")}
                    onClick={() => setKind(activeKind === k.id ? null : k.id)}
                  >
                    <k.icon size={13} /> {k.label} <span>{kindCounts.get(k.id)}</span>
                  </button>
                ))}
              </div>
            )}

            {view === "list" && (
            <div className="list-head">
              <input
                type="checkbox"
                checked={allTicked}
                disabled={rows.length === 0}
                title={allTicked ? "Untick these files" : "Tick every file listed"}
                onChange={() =>
                  setSelected((prev) => {
                    const next = new Set(prev);
                    for (const r of sorted) {
                      if (allTicked) next.delete(r.path);
                      else next.add(r.path);
                    }
                    return next;
                  })
                }
              />
              <span>Name</span>
              <span>Type</span>
              <span className="r">Size</span>
            </div>
            )}

            {view === "grid" ? (
              <div className="fgrid" ref={gridRef} tabIndex={0} onKeyDown={onKeys} style={{ "--tile": `${tile}px` } as React.CSSProperties}>
                {folders.map((f) => {
                  const pics = samples[f.name] ?? [];
                  return (
                    <button key={f.name} className="fcard folder" onClick={() => loadDir(dir ? `${dir}/${f.name}` : f.name)} onContextMenu={(e) => folderMenu(e, f.name)} title={f.name}>
                      <span className={"fcard-art" + (pics.length ? ` pics n${pics.length}` : "")}>
                        {pics.length ? pics.map((p) => <FileThumb key={p} path={p} ext={p.slice(p.lastIndexOf(".") + 1)} ver={thumbVer} className="fcard-pic" icon={16} />) : <Folder size={34} />}
                        {pics.length > 0 && <Folder className="fcard-mark" size={16} />}
                      </span>
                      <span className="fcard-name">{folderLabel(dir ? `${dir}/${f.name}` : f.name, f.name, heroNames)}</span>
                      <span className="fcard-sub">{grouped(f.file_count)} file{f.file_count === 1 ? "" : "s"}</span>
                    </button>
                  );
                })}
                {rows.map((r) => {
                  const k = fileKind(r.ext);
                  return (
                    <div
                      key={r.path}
                      data-p={r.path}
                      className={"fcard" + (focused?.path === r.path ? " focused" : "") + (selected.has(r.path) ? " ticked" : "")}
                      onClick={() => setFocused(r)}
                      onDoubleClick={() => r.ext === "vmdl_c" && openModel(r.path)}
                      onContextMenu={(e) => fileMenu(e, r)}
                      title={r.path}
                    >
                      <input type="checkbox" checked={selected.has(r.path)} onClick={(e) => e.stopPropagation()} onChange={() => toggle(r.path)} />
                      <FileThumb path={r.path} ext={r.ext} ver={thumbVer} className="fcard-art" />
                      {r.ext === "vsnd_c" && (
                        <button
                          className="fcard-play"
                          title="Play"
                          onClick={(e) => {
                            e.stopPropagation();
                            playSound(r.path);
                          }}
                        >
                          <Play size={14} />
                        </button>
                      )}
                      <span className="fcard-name">{baseName(r.path).replace(`.${r.ext}`, "")}</span>
                      <span className="fcard-sub">
                        <span className={`tbadge ft-${k.tone}`}>{k.label}</span> {fmtSize(sizeOf(r))}
                        {isChanged(r.path) && <span className="tbadge ft-purple">edited</span>}
                      </span>
                    </div>
                  );
                })}
                {sorted.length > rows.length && (
                  <button className="fgrid-more" onClick={() => setMost((n) => n + 400)}>
                    Show {Math.min(400, sorted.length - rows.length)} more of {grouped(sorted.length)}
                  </button>
                )}
                {!searching && listing && folders.length === 0 && rows.length === 0 && <div className="empty muted">Empty folder.</div>}
                {searching && search && search.matches === 0 && <div className="empty muted">Nothing matches that.</div>}
              </div>
            ) : (
            <div className="list" ref={gridRef} tabIndex={0} onKeyDown={onKeys}>
              {folders.map((f) => (
                <div key={f.name} className="row folder" onClick={() => loadDir(dir ? `${dir}/${f.name}` : f.name)} onContextMenu={(e) => folderMenu(e, f.name)}>
                  <span className="row-icon folder">
                    <Folder size={15} />
                  </span>
                  <span className="path">{folderLabel(dir ? `${dir}/${f.name}` : f.name, f.name, heroNames)}</span>
                  <span className="muted small">Folder</span>
                  <span className="size">{grouped(f.file_count)} file{f.file_count === 1 ? "" : "s"}</span>
                </div>
              ))}

              {rows.map((r) => {
                const k = fileKind(r.ext);
                return (
                  <div
                    key={r.path}
                    className={"row" + (focused?.path === r.path ? " focused" : "") + (selected.has(r.path) ? " ticked" : "")}
                    data-p={r.path}
                    onClick={() => setFocused(r)}
                    onDoubleClick={() => r.ext === "vmdl_c" && openModel(r.path)}
                    onContextMenu={(e) => fileMenu(e, r)}
                  >
                    <input
                      type="checkbox"
                      checked={selected.has(r.path)}
                      onClick={(e) => e.stopPropagation()}
                      onChange={() => toggle(r.path)}
                    />
                    <span className="path" title={r.path}>
                      <FileThumb path={r.path} ext={r.ext} ver={thumbVer} className="row-icon row-pic" icon={14} />
                      {searching ? (
                        <span className="pname">
                          <span className="pdir">{r.path.slice(0, r.path.lastIndexOf("/") + 1)}</span>
                          {baseName(r.path)}
                        </span>
                      ) : (
                        <span className="pname">{baseName(r.path)}</span>
                      )}
                    </span>
                    <span className="tbadge-cell">
                      <span className={`tbadge ft-${k.tone}`}>{k.label}</span>
                      {isChanged(r.path) && (
                        <span className="tbadge ft-purple" title="Changed in your mod">
                          edited
                        </span>
                      )}
                    </span>
                    <span className="size">{fmtSize(sizeOf(r))}</span>
                  </div>
                );
              })}

              {sorted.length > rows.length && (
                <button className="fgrid-more" onClick={() => setMost((n) => n + 400)}>
                  Show more ({grouped(sorted.length)} files)
                </button>
              )}
              {!searching && listing && folders.length === 0 && rows.length === 0 && (
                <div className="empty muted">Empty folder.</div>
              )}
              {searching && search && search.matches === 0 && <div className="empty muted">Nothing matches that.</div>}
            </div>
            )}
          </section>

          <aside className={"details" + (wide ? " wide" : "")}>
            {focused ? (
              <FileDetails
                key={focused.path + ":" + undoVer}
                file={focused}
                previewVer={previewVer}
                editCount={texEdits.size}
                onPatched={() => {
                  setPreviewVer((v) => v + 1);
                  void loadTexEdits();
                }}
                wide={wide}
                onToggleWide={() => setWide((w) => !w)}
                onExtract={() => extractPaths([focused.path])}
                onVpk={() => filesToVpk(baseName(focused.path).replace(/\..*$/, ""), { paths: [focused.path] })}
              />
            ) : (
              <VpkOverview key={previewVer + ":" + (vpkPath ?? "")} onOpenDir={(d) => void loadDir(d)} />
            )}
          </aside>
        </div>
      )}
    </div>
  );
}

function FileDetails({
  file,
  wide,
  onToggleWide,
  onExtract,
  onVpk,
  previewVer,
  editCount,
  onPatched,
}: {
  file: EntryInfo;
  wide: boolean;
  onToggleWide: () => void;
  onExtract: () => void;
  onVpk: () => void;
  previewVer: number;
  editCount: number;
  onPatched: () => void;
}) {
  const k = fileKind(file.ext);
  const [copied, setCopied] = useState(false);
  const [swap, setSwap] = useState<ModelEditInfo | null>(null);
  useEffect(() => void setCopied(false), [file.path]);
  const dirPart = file.path.slice(0, file.path.lastIndexOf("/"));
  return (
    <div className="fd">
      <div className="fd-head">
        <span className={`fd-icon ft-${k.tone}`}>
          <k.icon size={20} />
        </span>
        <div className="fd-title">
          <div className="fd-name" title={file.path}>
            {baseName(file.path)}
          </div>
          <div className="fd-sub">
            <span className={`tbadge ft-${k.tone}`}>{k.label}</span>
            <span className="muted">.{file.ext || "?"}</span>
            <span className="muted">·</span>
            <span className="muted" title={swap && swap.files > 1 ? `With all ${swap.files} files that come with it` : undefined}>{fmtSize(swap?.bytes ?? file.size)}</span>
            {swap ? (
              <span className="tbadge ft-purple" title={`${swap.model} from ${swap.source}`}>replaced</span>
            ) : (
              file.origin === "game" && <span className="tbadge ft-slate">from game</span>
            )}
          </div>
        </div>
      </div>

      <div className="fd-preview">
        <Preview key={previewVer} path={file.path} ext={file.ext} wide={wide} onToggleWide={onToggleWide} />
      </div>

      {(file.ext === "vtex_c" || file.ext === "vmat_c") && (
        <TextureCards file={file} ver={previewVer} onPatched={onPatched} />
      )}
      {file.ext === "vmdl_c" && <ModelSwapCard file={file} edit={swap} setEdit={setSwap} onChanged={onPatched} />}
      {editCount > 0 && (file.ext === "vtex_c" || file.ext === "vmat_c") && (
        <div className="fd-test">
          <div className="sec-title">Try it in game</div>
          <GameTest refresh={editCount * 1000 + previewVer} bare />
        </div>
      )}

      <div className="fd-path">
        <span className="muted small">Folder</span>
        <span className="mono">{dirPart || "/"}</span>
      </div>

      <div className="fd-actions">
        <button onClick={onExtract}>
          <Download size={14} /> Extract…
        </button>
        <button onClick={onVpk}>
          <PackagePlus size={14} /> To VPK…
        </button>
        <button
          className="ghost"
          onClick={() =>
            navigator.clipboard
              ?.writeText(file.path)
              .then(() => setCopied(true))
              .catch(() => {})
          }
        >
          {copied ? <Check size={14} /> : <Copy size={14} />} {copied ? "Copied" : "Copy path"}
        </button>
      </div>
    </div>
  );
}

/** What was put into a texture or material, and the files Undo takes back for each card. */

function TextureCards({ file, ver, onPatched }: { file: EntryInfo; ver: number; onPatched: () => void }) {
  const [cards, setCards] = useState<TexCards | null>(null);
  useEffect(() => {
    let live = true;
    editCall("texture_cards", { path: file.path })
      .then((c) => live && setCards(c))
      .catch(() => live && setCards(null));
    return () => {
      live = false;
    };
  }, [file.path, ver]);
  // Undoing one takes the other along when a file holds both.
  const both = !!cards && cards.alpha_files.some((p) => cards.picture_files.includes(p));
  return (
    <>
      <ImageCard file={file} cards={cards} both={both} onPatched={onPatched} />
      <AlphaCard file={file} cards={cards} both={both} onPatched={onPatched} />
    </>
  );
}

type CardProps = { file: EntryInfo; cards: TexCards | null; both: boolean; onPatched: () => void };

/** Swap a texture's picture (or a material's color texture) for a PNG/JPG. */
function ImageCard({ file, cards, both, onPatched }: CardProps) {
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState("");
  // What the last picture did, known until the file is left.
  const [last, setLast] = useState<{
    skipped?: string[];
    width: number;
    height: number;
    png_width: number;
    png_height: number;
    png_alpha: boolean;
    fitted?: boolean;
    material?: string;
    written?: string[];
  } | null>(null);
  const done = !!cards?.picture;
  async function pick() {
    const img = await open({ multiple: false, title: "New image for this texture", filters: [{ name: "Image", extensions: ["png", "jpg", "jpeg"] }] });
    if (typeof img !== "string") return;
    setBusy(true);
    setErr("");
    try {
      setLast(await editCall("texture_image", { path: file.path, pngPath: img }));
      onPatched();
    } catch (e) {
      setErr(String(e));
    } finally {
      setBusy(false);
    }
  }
  async function undo() {
    await editCall("texture_revert", { paths: cards?.picture_files ?? [], material: file.ext === "vmat_c" ? file.path : null }).catch((e) => setErr(String(e)));
    setLast(null);
    onPatched();
  }
  const size = last && `, at the texture's size (${last.width}×${last.height}${last.png_width !== last.width || last.png_height !== last.height ? `, ${last.fitted ? "padded with clear space from" : isStretched(last) ? "stretched from" : "scaled from"} ${last.png_width}×${last.png_height}` : ""})`;
  const alpha = !last ? "" : last.material ? ` Its transparency came along: ${baseName(last.material)} was opaque, so it now cuts the clear parts out (written: ${(last.written ?? []).map(baseName).join(", ")}).` : last.png_alpha ? " Its transparency came along." : " The texture kept its own transparency.";
  return (
    <div className={"alpha-card" + (done ? " done" : "")}>
      <div className="alpha-head">
        <ImageUp size={15} />
        <b>Image</b>
        {done && <span className="tbadge ft-purple">replaced</span>}
      </div>
      <p className="muted small">
        {done
          ? `Your image is in${size ?? ""}.${alpha} The viewer shows it now; it goes into the game when you test or save the mod.`
          : file.ext === "vmat_c"
            ? "Swap this material's main picture (its color texture) for your own PNG or JPG. Use the same layout as the original (same UVs)."
            : "Swap this texture's picture for your own PNG or JPG. It is scaled to the texture's size and kept in the same format."}
      </p>
      {done && !!last?.skipped?.length && <p className="status small">Another copy of the picture keeps the old one: {last.skipped.join("; ")}</p>}
      <div className="alpha-actions">
        <button className={done || cards?.alpha ? "" : "primary"} onClick={pick} disabled={busy}>
          <ImageUp size={14} /> {busy ? "Rebuilding texture…" : done ? "Use another image…" : "Replace image…"}
        </button>
        {done && !busy && (
          <button className="ghost" onClick={undo}>
            <Undo2 size={14} /> Undo{both ? " (also removes the transparency)" : ""}
          </button>
        )}
      </div>
      {err && <p className="vfx-err small">{err}</p>}
    </div>
  );
}

/** Put a PNG's transparency into a texture (or a material's color texture). */
function AlphaCard({ file, cards, both, onPatched }: CardProps) {
  const [busy, setBusy] = useState(false);
  const [outline, setOutline] = useState(true);
  const [err, setErr] = useState("");
  const done = !!cards?.alpha;
  async function pick() {
    const png = await open({ multiple: false, title: "PNG with the transparency to use", filters: [{ name: "PNG", extensions: ["png"] }] });
    if (typeof png !== "string") return;
    setBusy(true);
    setErr("");
    try {
      await editCall("texture_alpha", { path: file.path, pngPath: png, outline });
      onPatched();
    } catch (e) {
      setErr(String(e));
    } finally {
      setBusy(false);
    }
  }
  async function undo() {
    await editCall("texture_revert", { paths: cards?.alpha_files ?? [], material: file.ext === "vmat_c" ? file.path : null }).catch((e) => setErr(String(e)));
    onPatched();
  }
  return (
    <div className={"alpha-card" + (done ? " done" : "")}>
      <div className="alpha-head">
        <Droplet size={15} />
        <b>Transparency</b>
        {done && <span className="tbadge ft-purple">{Math.round(cards.transparent * 100)}% see-through</span>}
      </div>
      <p className="muted small">
        {done
          ? "Transparency copied from your picture. The model viewer shows it now; it goes into the game when you test or save the mod."
          : file.ext === "vmat_c"
            ? "Parts like hair cards showing up black? Copy the alpha of your original PNG into this material's color texture. An image you put in stays."
            : "Parts like hair cards showing up black? Copy the alpha of your original PNG into this texture. Its colors stay as they are."}{" "}
        Parts below half are cut out; there is no half-transparency.
      </p>
      {file.ext === "vmat_c" && (
        <label className="alpha-opt" title="Deadlock draws a dark outline on every edge. On cut-out hair that is every strand, which makes the hair look like a black mass.">
          <input type="checkbox" checked={outline} onChange={(e) => setOutline(e.target.checked)} /> No dark outline on the cut-out parts
          {cards?.outline && <span className="tbadge ft-purple">on</span>}
        </label>
      )}
      <div className="alpha-actions">
        <button className={done ? "" : "primary"} onClick={pick} disabled={busy}>
          <Droplet size={14} /> {busy ? "Rebuilding texture…" : done ? "Use another PNG…" : "Add alpha from PNG…"}
        </button>
        {done && !busy && (
          <button className="ghost" onClick={undo}>
            <Undo2 size={14} /> Undo{both ? " (also removes your image)" : ""}
          </button>
        )}
      </div>
      {err && <p className="vfx-err small">{err}</p>}
    </div>
  );
}

/** Put another model (from a VPK, or a compiled .vmdl_c on disk) in place of this one. */
function ModelSwapCard({ file, edit, setEdit, onChanged }: { file: EntryInfo; edit: ModelEditInfo | null; setEdit: (e: ModelEditInfo | null) => void; onChanged: () => void }) {
  const [choices, setChoices] = useState<{ source: string; models: string[] } | null>(null);
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState("");
  // What went with the last swap or revert; gone after any later change.
  const [note, setNote] = useState<{ head: string; list: Dropped[] } | null>(null);
  const [showMissing, setShowMissing] = useState(false);
  const load = () =>
    editCall("model_edits")
      .then((l) => setEdit(l.find((e) => e.target === file.path) ?? null))
      .catch(() => {});
  useEffect(() => {
    setNote(null);
    void load();
  }, [file.path]);
  useExternalEdits(load);
  useEffect(() => {
    if (!note) return;
    const clear = () => setNote(null);
    window.addEventListener("df-edits", clear);
    window.addEventListener("df-undo", clear);
    return () => {
      window.removeEventListener("df-edits", clear);
      window.removeEventListener("df-undo", clear);
    };
  }, [note]);
  const tell = (list: Dropped[], by: "replace" | "revert") => {
    const head = droppedHead(list, by);
    setNote(head ? { head, list } : null);
  };
  async function replace(source: string, model?: string) {
    setBusy(true);
    setErr("");
    try {
      const r = await editCall("model_replace", { target: file.path, source, model: model ?? null });
      tell(r.dropped, "replace");
      setEdit(r);
      setChoices(null);
      onChanged();
    } catch (e) {
      setErr(String(e));
    } finally {
      setBusy(false);
    }
  }
  async function pick() {
    const src = await open({
      multiple: false,
      title: "New model: a mod VPK or a compiled .vmdl_c",
      filters: [{ name: "Model or VPK", extensions: ["vpk", "vmdl_c"] }],
    });
    if (typeof src !== "string") return;
    setErr("");
    try {
      const models = await editCall("model_sources", { source: src });
      const name = baseName(file.path);
      const auto = models.find((m) => m === file.path) ?? models.find((m) => baseName(m) === name) ?? (models.length === 1 ? models[0] : null);
      if (auto) await replace(src, auto);
      else setChoices({ source: src, models });
    } catch (e) {
      setErr(String(e));
    }
  }
  async function undo() {
    setErr("");
    try {
      if (cardUndo(!!note) === "step") {
        await undoLast();
        onChanged();
        return;
      }
      const gone = await editCall("model_revert", { targets: [file.path] });
      tell(gone, "revert");
    } catch (e) {
      setErr(String(e));
      return;
    }
    setEdit(null);
    onChanged();
  }
  return (
    <div className={"alpha-card" + (edit ? " done" : "")}>
      <div className="alpha-head">
        <Boxes size={15} />
        <b>Replace model</b>
        {edit && <span className="tbadge ft-purple">replaced</span>}
      </div>
      {edit ? (
        <p className="muted small">
          Now <span className="mono swap-path" title={edit.model}>{baseName(edit.model)}</span> from <span className="mono swap-path" title={edit.source}>{shortPath(edit.source)}</span>, with {edit.files} file
          {edit.files === 1 ? "" : "s"} ({fmtSize(edit.bytes)}). The viewer shows it now; it goes into the game when you test or save the mod.
        </p>
      ) : (
        <p className="muted small">
          Swap this model for another one: pick a mod VPK (like the one your Blender build makes) or a compiled .vmdl_c. Its meshes, materials and
          textures come along. Works best with a model made for the same hero, so the animations fit.
        </p>
      )}
      {edit && edit.missing.length > 0 && (
        <p className="status small">
          {edit.missing.length} file{edit.missing.length === 1 ? "" : "s"} it needs {edit.missing.length === 1 ? "was" : "were"} not found anywhere.{" "}
          <button className="small-btn ghost" onClick={() => setShowMissing((v) => !v)}>
            {showMissing ? "Hide" : "Show"}
          </button>
          {showMissing && (
            <span className="mono" style={{ display: "block", whiteSpace: "pre-wrap" }}>
              {edit.missing.join("\n")}
            </span>
          )}
        </p>
      )}
      {choices && (
        <div className="model-choices">
          <span className="muted small">That VPK has {choices.models.length} models. Which one?</span>
          {choices.models.map((m) => (
            <button key={m} className="small-btn ghost mono" disabled={busy} onClick={() => replace(choices.source, m)} title={m}>
              {m}
            </button>
          ))}
        </div>
      )}
      <div className="alpha-actions">
        <button className={edit ? "" : "primary"} onClick={pick} disabled={busy}>
          <Boxes size={14} /> {busy ? "Gathering files…" : edit ? "Use another model…" : "Replace with…"}
        </button>
        {(edit || note) && !busy && (
          <button className="ghost" onClick={undo}>
            <Undo2 size={14} /> {note ? "Undo" : "Back to the original model"}
          </button>
        )}
      </div>
      {edit && (
        <div className="fd-test">
          <GameTest refresh={edit.files + edit.bytes} bare />
        </div>
      )}
      {note && (
        <div className="status small dropped">
          {note.head}
          <ul>
            {note.list.map((d) => (
              <li key={d.kind + d.path} title={d.path}>
                {droppedText(d)}
              </li>
            ))}
          </ul>
        </div>
      )}
      {err && <p className="vfx-err small">{err}</p>}
    </div>
  );
}

async function listDirFolders(dir: string, game = false): Promise<{ name: string; file_count: number }[]> {
  const r = await editCall("list_dir", { dir, game });
  return r.folders;
}
