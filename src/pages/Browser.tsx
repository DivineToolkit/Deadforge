import { copyText } from "../lib/copyText";
import { useCallback, useContext, useEffect, useRef, useState } from "react";
import { leaveMod, notifyEdits, offerSaved, useExternalEdits } from "../lib/edits";
import { showError } from "../lib/call";
import { editCall } from "../lib/editCall";
import { afterPending } from "../lib/pending";
import { listen } from "../lib/listen";
import { open } from "@tauri-apps/plugin-dialog";
import FolderTree, { folderLabel } from "../components/FolderTree";
import { useHeroNames } from "../lib/heroes";
import { heroTexts } from "../lib/heroSearch";
import { imageIn, replaceImages } from "../lib/imageEdits";
import { howOf, NOTHING, pick, reached, step, tick, type Picks } from "../lib/pick";
import FileDetails, { type EntryInfo } from "../components/FileDetails";
import FindBox from "../components/FindBox";
import { usePane } from "../components/PaneGrip";
import Popover from "../components/Popover";
import { fileCount, fileKind, fmtSize, KIND_ORDER } from "../components/fileTypes";
import ShaderToggle from "../components/ShaderToggle";
import { ArrowUp, Boxes, ChevronRight, Copy, Download, Folder, FolderOpen, Info, LayoutGrid, Link2, List, MoreHorizontal, Package, PackagePlus, PanelLeft, Play, SlidersHorizontal, SquareCheck, TriangleAlert, Unlink, X } from "lucide-react";
import FileThumb from "../components/FileThumb";
import { rememberGame, savedGame } from "../lib/gamePath";
import { openMenu, type MenuItem } from "../components/ContextMenu";
import { filesToVpk, toFolder } from "../lib/extract";
import { noted, wasCancelled } from "../lib/jobs";
import { useSaidHere } from "../lib/saidHere";
import { OnPage } from "../lib/onPage";
import { latest, listReplies } from "../lib/latest";
import OpenedBefore from "../components/OpenedBefore";
import { reloadedText, withMoved, withOpened, type Opened, type Recent } from "../lib/recent";
import { toast } from "../lib/toast";
import VpkOverview from "../components/VpkOverview";
import type { LayerInfo } from "../types";
import { grouped } from "../lib/numbers";
import "./images.css";
import "./browser.css";

type SearchResult = { total_files: number; matches: number; exts: Record<string, number>; rows: EntryInfo[]; layers: LayerInfo };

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
let asked = 0;
/** Play a sound from its tile (again = stop). */
function playSound(path: string) {
  const same = player && !player.paused && player.dataset.path === path;
  player?.pause();
  // One that is still being read must not start beside the next.
  const mine = ++asked;
  if (same) return;
  editCall("voice_audio", { clip: path })
    .then((b) => {
      if (mine !== asked) return;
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
  // What is picked, over the folders: a plain click takes one file and leaves the rest.
  const [sel, setSel] = useState<Picks>(NOTHING);
  // The files that were seen, to know what is picked in a folder that was left.
  const met = useRef(new Map<string, EntryInfo>()).current;
  const [about, setAbout] = useState(false);
  const { pane, grip } = usePane("files", [170, 460]);
  const [tree, setTree] = useState(() => localStorage.getItem("df.browser.tree") !== "0");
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
      // One file goes with its folder; several were gathered on purpose.
      if (d !== dirRef.current) setSel((s) => (s.set.size > 1 ? { ...s, at: null } : NOTHING));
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
      const prev = savedGame();
      let r: SearchResult;
      try {
        r = (await editCall("open_vpk", { path: picked, gamePath: prev, discard })) as SearchResult;
      } catch (e) {
        if (!prev) throw e;
        r = (await editCall("open_vpk", { path: picked, discard })) as SearchResult;
      }
      if (r.layers.game_path) rememberGame(r.layers.game_path);
      setLayers(r.layers);
      setVpkPath(picked);
      setReloads((n) => n + 1);
      loadChanged();
      setTotalFiles(r.total_files);
      setQuery("");
      setSearch(null);
      setSel(NOTHING);
      met.clear();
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
      if (picked) rememberGame(picked, true);
      setLayers(r.layers);
      setReloads((n) => n + 1);
      setTotalFiles(r.total_files);
      setSearch(query.trim() ? await find(query, kind) : null);
      setSel(NOTHING);
      await loadDir(dir);
      setStatus("");
      if (vpkPath) onChanged({ path: vpkPath, files: r.total_files, game: r.layers.game_path });
    } catch (e) {
      setStatus(`Error: ${e}`);
    }
  }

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
    const also = heroTexts(q, heroNames);
    const search = async (exts?: string[]) => (await editCall("search_vpk", { query: q, also, exts, game: gameRef.current })) as SearchResult;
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
    setMost(400);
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

  async function extractPaths(paths: string[]) {
    const out = await open({ directory: true, multiple: false, title: "Where to extract to" });
    if (typeof out !== "string") return;
    try {
      setStatus("");
      const n = await editCall("extract_entries", { paths, outDir: out });
      toast(`Extracted ${fileCount(n)} to ${out}`);
    } catch (e) {
      if (!wasCancelled(e)) return said.ended("extract", e), setStatus(`Error: ${e}`);
      noted("extract", "cancelled", e);
      setStatus(EXTRACT_CANCELLED);
    }
  }

  const searching = query.trim() !== "";
  const allRows: EntryInfo[] = searching ? (search?.rows ?? []) : (listing?.files ?? []);
  for (const r of allRows) met.set(r.path, r);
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
  const order = sorted.map((r) => r.path);
  const picked = [...sel.set].flatMap((p) => met.get(p) ?? []);
  const one = picked.length === 1 ? picked[0] : null;
  const elsewhere = picked.filter((r) => !order.includes(r.path)).length;
  const thumbVer = `${vpkPath}:${previewVer}`;
  const openModel = (path: string) => void editCall("open_viewer_window", { path }).catch((e) => showError(e));
  const copy = (text: string) => void copyText(text);
  const vpkName = (paths: string[]) => (paths.length === 1 ? baseName(paths[0]).replace(/\..*$/, "") : "files");
  /** Right click on a file: it, or everything picked when it is one of those. */
  const fileMenu = (e: React.MouseEvent, r: EntryInfo) => {
    const paths = sel.set.has(r.path) ? [...sel.set] : [r.path];
    const many = paths.length > 1;
    if (!sel.set.has(r.path)) setSel({ set: new Set([r.path]), at: r.path });
    const items: MenuItem[] = [
      { title: many ? `${grouped(paths.length)} files` : baseName(r.path) },
      ...(!many && r.ext === "vmdl_c" ? [{ label: "Open in the model viewer", icon: Boxes, keys: "Enter", run: () => openModel(r.path) }] : []),
      ...(!many && r.ext === "vsnd_c" ? [{ label: "Play", icon: Play, keys: "Enter", run: () => playSound(r.path) }] : []),
      { label: "Extract…", icon: Download, run: () => void extractPaths(paths) },
      { label: many ? "Save them as a VPK…" : "Save as its own VPK…", icon: PackagePlus, run: () => void filesToVpk(vpkName(paths), { paths }) },
      "line",
      ...(searching && !many ? [{ label: "Show in its folder", icon: Folder, run: () => showIn(r) }] : []),
      { label: many ? "Copy paths" : "Copy path", icon: Copy, run: () => copy(paths.join("\n")) },
    ];
    openMenu(e, items);
  };
  const folderMenu = (e: React.MouseEvent, name: string) => {
    const full = dir ? `${dir}/${name}` : name;
    openMenu(e, [
      { title: full },
      { label: "Open", icon: FolderOpen, run: () => void loadDir(full) },
      { label: "Extract folder…", icon: Download, run: () => void toFolder((out) => editCall("extract_folder", { dir: full, outDir: out, game: gameFiles }).then((n) => `Extracted ${fileCount(n)} to ${out}`)) },
      { label: "Save folder as a VPK…", icon: PackagePlus, run: () => void filesToVpk(name, { folders: [full], game: gameFiles }) },
      "line",
      { label: "Copy path", icon: Copy, run: () => copy(full) },
    ]);
  };
  const setGame = (on: boolean) => {
    gameRef.current = on;
    setGameFiles(on);
    localStorage.setItem("df.browser.game", on ? "1" : "0");
    void loadDir(dir);
  };
  const showTree = (on: boolean) => {
    setTree(on);
    localStorage.setItem("df.browser.tree", on ? "1" : "0");
  };
  const up = () => void loadDir(dir.split("/").slice(0, -1).join("/"));
  const showIn = (r: EntryInfo) => {
    setQuery("");
    void loadDir(r.path.slice(0, Math.max(0, r.path.lastIndexOf("/")))).then(() => setSel({ set: new Set([r.path]), at: r.path }));
  };
  const goTo = (d: string) => {
    setQuery("");
    void loadDir(d);
  };
  const pageMenu = (e: React.MouseEvent) =>
    openMenu(e, [
      { label: about ? "Hide what is in this mod" : "What is in this mod", icon: Info, run: () => (setAbout(!about), setSel(NOTHING)) },
      { label: "Pick everything shown", icon: SquareCheck, keys: "Ctrl+A", off: !order.length, run: () => setSel({ set: new Set(order), at: null }) },
      "line",
      { title: layers?.game_path ? "The game's files are linked" : "The game's files are not linked" },
      { label: layers?.game_path ? "Use another game VPK…" : "Link the game VPK…", icon: Link2, run: () => void changeGameVpk(false) },
      ...(layers?.game_path ? [{ label: "Unlink the game", icon: Unlink, run: () => void changeGameVpk(true) }] : []),
      "line",
      { label: "Open another mod…", icon: FolderOpen, keys: "Ctrl+O", run: () => void openVpk() },
    ]);
  /** Arrow keys walk the files, Enter opens, Backspace goes up. */
  const onKeys = (e: React.KeyboardEvent) => {
    if ((e.target as HTMLElement).tagName === "INPUT") return;
    // A folder keeps its own Enter and Space, whatever file is picked.
    if ((e.target as HTMLElement).closest("button") && (e.key === "Enter" || e.key === " ")) return;
    const cols = view === "grid" && gridRef.current ? getComputedStyle(gridRef.current).gridTemplateColumns.split(" ").length : 1;
    const by: Record<string, number> = { ArrowRight: 1, ArrowLeft: -1, ArrowDown: cols, ArrowUp: -cols, Home: -1e9, End: 1e9 };
    if (e.key in by) {
      const here = rows.map((r) => r.path);
      const to = step(here, reached(sel, here, e.shiftKey), by[e.key]);
      if (!to) return;
      setSel((s) => pick(s, order, to, { shift: e.shiftKey }));
      gridRef.current?.querySelector(`[data-p="${CSS.escape(to)}"]`)?.scrollIntoView({ block: "nearest" });
    } else if (e.key === "Backspace" && dir && !searching) up();
    else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "a") setSel({ set: new Set(order), at: sel.at });
    else if (e.key === "Escape") setSel(NOTHING);
    else if (e.key === "Enter" && one?.ext === "vmdl_c") openModel(one.path);
    else if ((e.key === "Enter" || e.key === " ") && one?.ext === "vsnd_c") playSound(one.path);
    else return;
    e.preventDefault();
  };
  /** A picture dropped on a texture takes its place. */
  const dropOn = (r: EntryInfo) =>
    r.ext !== "vtex_c" && r.ext !== "vmat_c"
      ? {}
      : {
          onDragOver: (e: React.DragEvent) => (e.preventDefault(), e.currentTarget.classList.add("drop")),
          onDragLeave: (e: React.DragEvent) => e.currentTarget.classList.remove("drop"),
          onDrop: (e: React.DragEvent) => {
            e.currentTarget.classList.remove("drop");
            const f = imageIn(e.dataTransfer);
            if (!f) return;
            e.preventDefault();
            setSel({ set: new Set([r.path]), at: r.path });
            void replaceImages([r.path], f, () => baseName(r.path)).then((x) => x && patched(), (er) => showError(er));
          },
        };
  const patched = () => setPreviewVer((v) => v + 1);
  const rowProps = (r: EntryInfo) => ({
    "data-p": r.path,
    role: "option",
    "aria-selected": sel.set.has(r.path),
    title: r.path,
    onClick: (e: React.MouseEvent) => (gridRef.current?.focus({ preventScroll: true }), setSel((s) => pick(s, order, r.path, howOf(e)))),
    onDoubleClick: () => (r.ext === "vmdl_c" ? openModel(r.path) : r.ext === "vsnd_c" ? playSound(r.path) : r.ext === "vtex_c" ? setWide(true) : undefined),
    onContextMenu: (e: React.MouseEvent) => fileMenu(e, r),
    ...dropOn(r),
  });
  const box = (r: EntryInfo) => (
    <input type="checkbox" tabIndex={-1} aria-label={`Pick ${baseName(r.path)}`} checked={sel.set.has(r.path)} onChange={() => {}} onClick={(e) => (e.stopPropagation(), setSel((s) => tick(s, order, r.path, howOf(e))))} />
  );
  const crumbs = dir ? dir.split("/") : [];
  const folders = !searching && !activeKind ? (listing?.folders ?? []) : [];
  const nothing = searching ? (search && !search.matches ? "Nothing has that name." : null) : listing && !folders.length && !rows.length ? "This folder is empty." : null;
  const moreRows =
    sorted.length > rows.length ? (
      <button className="fb-rest" onClick={() => setMost((n) => n + 400)}>
        Show {grouped(Math.min(400, sorted.length - rows.length))} more of {grouped(sorted.length)}
      </button>
    ) : (
      searching && search && search.matches > search.rows.length && !activeKind && <p className="fb-rest muted">These are the first {grouped(search.rows.length)}. Type more of the name to narrow it down.</p>
    );
  const bad = status.startsWith("Error");
  const note = status && (
    <div className={"lib-note" + (bad ? " bad" : "")} role={bad ? "alert" : "status"}>
      {bad && <TriangleAlert size={15} />}
      <span>{status.replace(/^Error: /, "")}</span>
      <button className="icon-btn" title="Close" aria-label="Close" onClick={() => setStatus("")}>
        <X size={15} />
      </button>
    </div>
  );

  if (!vpkPath) {
    return (
      <div className="ip fb">
        <div className="ip-main">
          {note}
          <div className="lib-none">
            <Package size={34} strokeWidth={1.5} />
            <b>Open a mod to look at its files</b>
            <p>A mod is a .vpk file, or a .zip with one in it. To start from the game itself, open its pak01_dir.vpk.</p>
            <button className="primary" onClick={() => void openVpk()}>
              Open a mod…
            </button>
            <OpenedBefore recent={recentVpks().slice(0, 6)} open={(path) => void openVpk(path)} />
          </div>
        </div>
      </div>
    );
  }
  return (
    <div className="ip fb">
      {tree && (
        <aside className={"fb-tree " + pane.className} style={pane.style} aria-label="Folders">
          <FolderTree key={`${reloads} ${gameFiles ? "game" : "mod"}`} selected={searching ? "\0" : dir} onSelect={goTo} loadChildren={(d) => listDirFolders(d, gameFiles)} />
          {grip}
        </aside>
      )}
      <div className="ip-main">
        <div className="ip-top">
          <button className={"icon-btn" + (tree ? " on" : "")} aria-pressed={tree} title="Folders" aria-label="Folders" onClick={() => showTree(!tree)}>
            <PanelLeft size={16} />
          </button>
          <button className="icon-btn" disabled={!dir || searching} title="Up one folder (Backspace)" aria-label="Up one folder" onClick={up}>
            <ArrowUp size={16} />
          </button>
          <nav className="fb-crumbs" aria-label="Where you are">
            {searching ? (
              <span className="fb-found">
                {search ? `${grouped(search.matches)} found` : "Searching…"}
              </span>
            ) : (
              <>
                <button aria-current={!dir ? "page" : undefined} onClick={() => void loadDir("")}>
                  All files
                </button>
                {crumbs.map((c, i) => (
                  <span key={i}>
                    <ChevronRight size={13} />
                    <button aria-current={i === crumbs.length - 1 ? "page" : undefined} title={c} onClick={() => void loadDir(crumbs.slice(0, i + 1).join("/"))}>
                      {c}
                    </button>
                  </span>
                ))}
              </>
            )}
          </nav>
          <FindBox shortcut label="Search all files" placeholder="Search all files" value={query} onChange={setQuery} />
          <button className={"chip" + (gameFiles ? " on" : "")} aria-pressed={gameFiles} title="Also list the game's own files, to replace things your mod does not have yet" onClick={() => setGame(!gameFiles)}>
            Game files
          </button>
          <Popover bare className="icon-btn" panel="fb-view" title="View" label={<SlidersHorizontal size={16} aria-label="View" />}>
            <div className="seg" role="group" aria-label="View">
              <button className={view === "grid" ? "on" : ""} aria-pressed={view === "grid"} onClick={() => setViewSaved("grid")}>
                <LayoutGrid size={14} /> Pictures
              </button>
              <button className={view === "list" ? "on" : ""} aria-pressed={view === "list"} onClick={() => setViewSaved("list")}>
                <List size={14} /> List
              </button>
            </div>
            <label className="lib-field">
              Sort by
              <select value={sort} onChange={(e) => setSort(e.target.value as typeof sort)}>
                <option value="name">Name</option>
                <option value="size">Size, largest first</option>
                <option value="type">Type</option>
              </select>
            </label>
            {view === "grid" && (
              <label className="lib-field">
                Size of the pictures
                <input
                  type="range"
                  min={80}
                  max={280}
                  step={10}
                  value={tile}
                  onChange={(e) => {
                    setTile(+e.target.value);
                    localStorage.setItem("df.browser.tile", e.target.value);
                  }}
                />
              </label>
            )}
            <ShaderToggle />
          </Popover>
          <button className="icon-btn" title="More" aria-label="More" aria-haspopup="menu" onClick={pageMenu}>
            <MoreHorizontal size={16} />
          </button>
        </div>
        {kinds.length > 1 && (
          <div className="ip-cats">
            <div className="chips" role="group" aria-label="Which files to show">
              <button className={"chip" + (!activeKind ? " on" : "")} aria-pressed={!activeKind} onClick={() => setKind(null)}>
                All <span className="muted">{grouped([...kindCounts.values()].reduce((a, b) => a + b, 0))}</span>
              </button>
              {kinds.map((k) => (
                <button key={k.id} className={"chip" + (activeKind === k.id ? " on" : "")} aria-pressed={activeKind === k.id} onClick={() => setKind(activeKind === k.id ? null : k.id)}>
                  {k.label} <span className="muted">{grouped(kindCounts.get(k.id) ?? 0)}</span>
                </button>
              ))}
            </div>
          </div>
        )}
        {note}
        {layers && !layers.game_path && !status && (
          <div className="lib-note">
            <Unlink size={15} />
            <span>The game was not found, so its voicelines, effects and textures are missing here.</span>
            <button className="small-btn" onClick={() => void changeGameVpk(false)}>
              Find it…
            </button>
          </div>
        )}
        {view === "grid" ? (
          <div className="fgrid" ref={gridRef} tabIndex={0} role="listbox" aria-multiselectable aria-label="Files" onKeyDown={onKeys} onClick={(e) => e.target === e.currentTarget && setSel(NOTHING)} style={{ "--tile": `${tile}px` } as React.CSSProperties}>
            {folders.length > 0 && (
              <div className="fdirs">
                {folders.map((f) => {
                  const pic = samples[f.name]?.[0];
                  const said = folderLabel(dir ? `${dir}/${f.name}` : f.name, f.name, heroNames);
                  return (
                    <button key={f.name} className="fdir" onClick={() => void loadDir(dir ? `${dir}/${f.name}` : f.name)} onContextMenu={(e) => folderMenu(e, f.name)} title={f.name}>
                      <span className="fdir-art">{pic ? <FileThumb path={pic} ext={pic.slice(pic.lastIndexOf(".") + 1)} ver={thumbVer} className="fdir-pic" icon={16} /> : <Folder size={20} strokeWidth={1.7} />}</span>
                      <b>{said.replace(` (${f.name})`, "")}</b>
                      <small>{said !== f.name ? `${f.name} · ` : ""}{fileCount(f.file_count)}</small>
                    </button>
                  );
                })}
              </div>
            )}
            {rows.map((r) => (
              <div key={r.path} className={"fcard" + (sel.set.has(r.path) ? " on" : "")} {...rowProps(r)}>
                {box(r)}
                <FileThumb path={r.path} ext={r.ext} ver={thumbVer} className="fcard-art" />
                {r.ext === "vsnd_c" && (
                  <button className="fcard-play" tabIndex={-1} title="Play" aria-label="Play" onDoubleClick={(e) => e.stopPropagation()} onClick={(e) => (e.stopPropagation(), playSound(r.path))}>
                    <Play size={15} />
                  </button>
                )}
                <span className="fcard-name">
                  {baseName(r.path).replace(`.${r.ext}`, "")}
                  {isChanged(r.path) && <i className="ip-dot" title="You changed it" />}
                </span>
                <span className="fcard-sub">{`${fileKind(r.ext).label} · ${fmtSize(sizeOf(r))}`}</span>
              </div>
            ))}
            {moreRows}
            {nothing && <p className="fb-none muted">{nothing}</p>}
          </div>
        ) : (
          <div className="fb-list" ref={gridRef} tabIndex={0} role="listbox" aria-multiselectable aria-label="Files" onKeyDown={onKeys} onClick={(e) => e.target === e.currentTarget && setSel(NOTHING)}>
            {folders.map((f) => (
              <button key={f.name} className="fb-row folder" onClick={() => void loadDir(dir ? `${dir}/${f.name}` : f.name)} onContextMenu={(e) => folderMenu(e, f.name)}>
                <Folder size={16} />
                <span className="fb-name">{folderLabel(dir ? `${dir}/${f.name}` : f.name, f.name, heroNames)}</span>
                <span className="fb-size">{fileCount(f.file_count)}</span>
              </button>
            ))}
            {rows.map((r) => (
              <div key={r.path} className={"fb-row" + (sel.set.has(r.path) ? " on" : "")} {...rowProps(r)}>
                {box(r)}
                <FileThumb path={r.path} ext={r.ext} ver={thumbVer} className="fb-pic" icon={14} />
                <span className="fb-name">
                  {baseName(r.path)}
                  {isChanged(r.path) && <i className="ip-dot" title="You changed it" />}
                  {searching && <small>{r.path.slice(0, Math.max(0, r.path.lastIndexOf("/")))}</small>}
                </span>
                <span className="fb-kind">{fileKind(r.ext).label}</span>
                <span className="fb-size">{fmtSize(sizeOf(r))}</span>
              </div>
            ))}
            {moreRows}
            {nothing && <p className="fb-none muted">{nothing}</p>}
          </div>
        )}
      </div>
      {one ? (
        <FileDetails
          key={one.path + ":" + undoVer}
          file={one}
          ver={previewVer}
          wide={wide}
          onWide={() => setWide((w) => !w)}
          onExtract={() => void extractPaths([one.path])}
          onVpk={() => void filesToVpk(vpkName([one.path]), { paths: [one.path] })}
          onFolder={() => showIn(one)}
          onOpenModel={() => openModel(one.path)}
          onPatched={patched}
        />
      ) : picked.length > 1 ? (
        <aside className="insp" aria-label="The picked files">
          <div>
            <h2>{fileCount(picked.length)}</h2>
            <p className="muted small">
              {fmtSize(picked.reduce((n, r) => n + sizeOf(r), 0))} together
              {elsewhere > 0 && `, ${grouped(elsewhere)} not shown here`}
            </p>
          </div>
          <div className="insp-acts">
            <button className="primary" onClick={() => void extractPaths([...sel.set])}>
              <Download size={15} /> Extract…
            </button>
            <button className="icon-btn" title="More" aria-label="More" aria-haspopup="menu" onClick={(e) => openMenu(e, [
              { label: "Save them as a VPK…", icon: PackagePlus, run: () => void filesToVpk("files", { paths: [...sel.set] }) },
              { label: "Copy paths", icon: Copy, run: () => copy([...sel.set].join("\n")) },
              "line",
              { label: "Pick nothing", icon: X, keys: "Esc", run: () => setSel(NOTHING) },
            ])}>
              <MoreHorizontal size={16} />
            </button>
          </div>
        </aside>
      ) : about ? (
        <aside className="insp" aria-label="What is in this mod">
          <VpkOverview key={previewVer + ":" + vpkPath} onOpenDir={goTo} onClose={() => setAbout(false)} />
        </aside>
      ) : null}
    </div>
  );
}

async function listDirFolders(dir: string, game = false): Promise<{ name: string; file_count: number }[]> {
  const r = await editCall("list_dir", { dir, game });
  return r.folders;
}
