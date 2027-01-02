import { AUDIO_FILTERS } from "../lib/audioFiles";
import { useEffect, useMemo, useRef, useState } from "react";
import { call, type Reply } from "../lib/call";
import { confirm, open } from "@tauri-apps/plugin-dialog";
import { ChevronRight, Folder, FolderOpen, FolderPlus, MoreHorizontal, Music, Pause, Pencil, Play, Plus, Scissors, Spline, Trash2, Upload } from "lucide-react";
import { openMenu, type MenuItem } from "./ContextMenu";
import { NOTHING, howOf, pick, type Picks } from "../lib/pick";

/** dataTransfer type of sounds dragged out of the library: JSON array of absolute paths. */
export const SOUND_MIME = "application/x-df-sounds";
/** dataTransfer type of a library entry being moved inside the library: its relative path. */
const MOVE_MIME = "application/x-df-sound-move"; // JSON array of relative paths

type Lib = Reply<"sounds_list">;
type Entry = Lib["entries"][number];

const parentOf = (p: string) => (p.includes("/") ? p.slice(0, p.lastIndexOf("/")) : "");
const kb = (b: number) => (b > 1048576 ? (b / 1048576).toFixed(1) + " MB" : Math.max(1, Math.round(b / 1024)) + " KB");

type Props = {
  onNote: (ok: boolean, text: string) => void;
  /** What the sounds would be used on ("3 lines"), when something is selected there. */
  useOn: string | null;
  onUse: (paths: string[]) => void;
  onMatch: (paths: string[]) => void;
  onCut: (title: string, load: () => Promise<ArrayBuffer>) => void;
  busy: boolean;
};

/**
 * Your own sounds, kept by Deadforge in folders. Drag a sound (or a whole folder) onto a voiceline,
 * a take or a group to use it; drop files from the desktop here to add them.
 */
export default function SoundLibrary({ onNote, useOn, onUse, onMatch, onCut, busy }: Props) {
  const [lib, setLib] = useState<Lib | null>(null);
  const [openDirs, setOpenDirs] = useState<Set<string>>(new Set([""]));
  const [cur, setCur] = useState(""); // folder new things go into
  const [newDir, setNewDir] = useState<string | null>(null);
  const [over, setOver] = useState<string | null>(null);
  const [playing, setPlaying] = useState<string | null>(null);
  const [renaming, setRenaming] = useState<string | null>(null);
  // Picked entries (click, Ctrl+click, Shift+click for a range).
  const [picks, setPicks] = useState<Picks>(NOTHING);
  const sel = picks.set;
  const setSel = (set: ReadonlySet<string>) => setPicks({ set, at: null });
  const audio = useRef<HTMLAudioElement | null>(null);
  const turn = useRef(0);

  const load = () =>
    call("sounds_list")
      .then(setLib)
      .catch((e) => onNote(false, String(e)));
  useEffect(() => {
    void load();
    return () => {
      turn.current++;
      audio.current?.pause();
    };
  }, []);

  const children = useMemo(() => {
    const m = new Map<string, Entry[]>();
    for (const e of lib?.entries ?? []) {
      const p = parentOf(e.path);
      if (!m.has(p)) m.set(p, []);
      m.get(p)!.push(e);
    }
    for (const l of m.values()) l.sort((a, b) => (a.dir === b.dir ? a.name.localeCompare(b.name) : a.dir ? -1 : 1));
    return m;
  }, [lib]);

  /** Entries in the order they show on screen (inside open folders only). */
  const visible = useMemo(() => {
    const out: string[] = [];
    const walk = (dir: string) => {
      for (const e of children.get(dir) ?? []) {
        out.push(e.path);
        if (e.dir && openDirs.has(e.path)) walk(e.path);
      }
    };
    walk("");
    return out;
  }, [children, openDirs]);
  const abs = (rel: string) => (lib ? `${lib.root}\\${rel.replace(/\//g, "\\")}` : rel);
  /** Every sound in a folder (and its subfolders), as absolute paths. */
  const soundsIn = (dir: string): string[] =>
    (lib?.entries ?? []).filter((e) => !e.dir && (dir === "" || e.path.startsWith(dir + "/"))).map((e) => abs(e.path));

  const dirs = useMemo(() => new Set((lib?.entries ?? []).filter((e) => e.dir).map((e) => e.path)), [lib]);
  /** The sounds among entries, and in their folders. */
  const filesOf = (list: Iterable<string>) => [...new Set([...list].flatMap((p) => (dirs.has(p) ? soundsIn(p) : [abs(p)])))];

  async function play(rel: string) {
    // One that is still being read must not start beside the next.
    const mine = ++turn.current;
    if (playing === rel) {
      audio.current?.pause();
      setPlaying(null);
      return;
    }
    audio.current?.pause();
    try {
      const buf = await call("sounds_read", { path: rel });
      if (mine !== turn.current) return;
      const a = new Audio(URL.createObjectURL(new Blob([buf])));
      a.onended = () => (URL.revokeObjectURL(a.src), setPlaying((p) => (audio.current === a ? null : p)));
      audio.current = a;
      setPlaying(rel);
      await a.play();
    } catch (e) {
      if (mine !== turn.current) return;
      onNote(false, String(e));
      setPlaying(null);
    }
  }

  async function addFiles() {
    const files = await open({ multiple: true, title: "Add sounds", filters: AUDIO_FILTERS });
    if (!files) return;
    const list = Array.isArray(files) ? files : [files];
    try {
      const { added: n, refused = [] } = await call("sounds_import", { dir: cur, paths: list });
      onNote(!refused.length, `Added ${n} sound${n === 1 ? "" : "s"}${cur ? ` to ${cur}` : ""}.` + (refused.length ? ` Not added: ${refused.join("; ")}` : ""));
      setOpenDirs((s) => new Set(s).add(cur));
      void load();
    } catch (e) {
      onNote(false, String(e));
    }
  }
  async function makeDir(name: string) {
    const n = name.trim().replace(/[\\/:*?"<>|]/g, "");
    setNewDir(null);
    if (!n) return;
    const p = cur ? `${cur}/${n}` : n;
    try {
      await call("sounds_mkdir", { path: p });
      setOpenDirs((s) => new Set(s).add(cur).add(p));
      setCur(p);
      void load();
    } catch (e) {
      onNote(false, String(e));
    }
  }
  async function del(list: string[]) {
    const files = new Set(list.flatMap((p) => (dirs.has(p) ? soundsIn(p) : [p]))).size;
    if (!(await confirm(`Delete ${files === 1 ? "this sound" : `${files} sounds`} from Deadforge? Voicelines that use ${files === 1 ? "it" : "them"} keep the sound.`, { title: "Delete sounds", kind: "warning" }))) return;
    const failed: string[] = [];
    // Folders last, so a folder and its own files don't trip over each other.
    for (const p of [...list].sort((a, b) => b.length - a.length)) {
      await call("sounds_delete", { path: p }).catch((e) => failed.push(String(e)));
      if (cur === p || cur.startsWith(p + "/")) setCur("");
    }
    if (failed.length) onNote(false, `Not deleted: ${failed.join("; ")}`);
    setSel(new Set());
    void load();
  }
  async function rename(e: Entry, to: string) {
    setRenaming(null);
    const ext = e.dir ? "" : (/\.[a-z0-9]+$/i.exec(e.name)?.[0] ?? "");
    const name = to.trim().replace(/[\\/:*?"<>|]/g, "");
    if (!name || name + ext === e.name) return;
    try {
      await call("sounds_rename", { path: e.path, name: name + ext });
      void load();
    } catch (err) {
      onNote(false, String(err));
    }
  }

  // Drops onto a folder: library entries move there, desktop files are added there.
  const dropProps = (dir: string) => ({
    onDragOver: (e: React.DragEvent) => {
      const t = [...e.dataTransfer.types];
      if (t.includes(MOVE_MIME) || t.includes("Files")) {
        e.preventDefault();
        e.stopPropagation();
        e.dataTransfer.dropEffect = t.includes("Files") ? "copy" : "move";
        setOver(dir);
      }
    },
    onDragLeave: () => setOver((o) => (o === dir ? null : o)),
    onDrop: async (e: React.DragEvent) => {
      const t = [...e.dataTransfer.types];
      if (!t.includes(MOVE_MIME) && !t.includes("Files")) return;
      e.preventDefault();
      e.stopPropagation();
      setOver(null);
      // Read everything now: the drop's data is gone once this handler awaits.
      const movingRaw = e.dataTransfer.getData(MOVE_MIME);
      const files = [...e.dataTransfer.files];
      try {
        if (movingRaw) {
          let moving: string[] = [];
          try {
            moving = JSON.parse(movingRaw);
          } catch {
            moving = [movingRaw];
          }
          // A picked folder carries its files along: don't move those on their own too.
          moving = moving.filter((p) => !moving.some((q) => q !== p && p.startsWith(q + "/")));
          let n = 0;
          for (const p of moving) {
            if (parentOf(p) === dir || dir === p || dir.startsWith(p + "/")) continue;
            await call("sounds_move", { path: p, toDir: dir });
            n++;
          }
          if (n) onNote(true, `Moved ${n} item${n === 1 ? "" : "s"} to ${dir || "the top"}.`);
          setSel(new Set());
        } else {
          let n = 0;
          const failed: string[] = [];
          for (const f of files) {
            try {
              await call("sounds_add", await f.arrayBuffer(), { headers: { "x-name": encodeURIComponent(f.name), "x-dir": encodeURIComponent(dir) } });
              n++;
            } catch (e) {
              failed.push(String(e));
            }
          }
          onNote(!failed.length, `Added ${n} sound${n === 1 ? "" : "s"}${dir ? ` to ${dir}` : ""}.` + (failed.length ? ` Not added: ${failed.join("; ")}` : ""));
        }
        setOpenDirs((s) => new Set(s).add(dir));
        void load();
      } catch (err) {
        onNote(false, String(err));
      }
    },
  });

  const drag = (e: React.DragEvent, entry: Entry) => {
    // Dragging a picked entry takes every picked one along.
    const group = sel.has(entry.path) ? [...sel] : [entry.path];
    if (!sel.has(entry.path)) setPicks({ set: new Set([entry.path]), at: entry.path });
    const paths = filesOf(group);
    e.dataTransfer.setData(SOUND_MIME, JSON.stringify(paths));
    e.dataTransfer.setData(MOVE_MIME, JSON.stringify(group));
    e.dataTransfer.setData("text/plain", group.length > 1 ? `${group.length} items` : entry.name);
    e.dataTransfer.effectAllowed = "copyMove";
  };

  const menu = (ev: React.MouseEvent, e: Entry) => {
    const list = sel.has(e.path) ? [...sel] : [e.path];
    if (!sel.has(e.path)) setPicks({ set: new Set(list), at: e.path });
    const one = list.length === 1;
    const items: MenuItem[] = [
      { title: one ? e.name : `${list.length} selected` },
      ...(one && !e.dir ? ([{ label: "Play", icon: Play, run: () => void play(e.path) }] as MenuItem[]) : []),
      { label: useOn ? `Use on ${useOn}` : "Use on the selected lines", icon: Upload, off: !useOn || busy, run: () => onUse(filesOf(list)) },
      { label: "Match to lines by name", icon: Spline, off: busy, run: () => onMatch(filesOf(list)) },
      ...(one && !e.dir ? ([{ label: "Cut or change volume…", icon: Scissors, run: () => onCut(e.name, () => call("sounds_read", { path: e.path })) }] as MenuItem[]) : []),
      ...(one ? ([{ label: "Rename", icon: Pencil, run: () => setRenaming(e.path) }] as MenuItem[]) : []),
      "line",
      { label: "Delete", icon: Trash2, danger: true, run: () => void del(list) },
    ];
    openMenu(ev, items);
  };

  const renderDir = (dir: string, depth: number): React.ReactNode =>
    (children.get(dir) ?? []).map((e) => {
      const isOpen = e.dir && openDirs.has(e.path);
      const into = e.dir ? dropProps(e.path) : {};
      return (
        <div key={e.path}>
          <div
            className={"snd-row" + (sel.has(e.path) ? " picked" : "") + (over === e.path ? " over" : "")}
            style={{ paddingLeft: 6 + depth * 16 }}
            draggable={renaming !== e.path}
            onDragStart={(ev) => drag(ev, e)}
            {...into}
            onContextMenu={(ev) => menu(ev, e)}
            onDoubleClick={() => (e.dir ? undefined : void play(e.path))}
            onClick={(ev) => {
              const how = howOf(ev);
              setPicks(pick(picks, visible, e.path, how));
              if (!e.dir || how.shift || how.ctrl) return;
              setCur(e.path);
              setOpenDirs((s) => {
                const x = new Set(s);
                if (!x.delete(e.path)) x.add(e.path);
                return x;
              });
            }}
            title={e.dir ? "Drag the folder onto a line or a group to use all its sounds" : "Drag onto a line to use it"}
          >
            {e.dir ? (
              <span className="snd-play">{isOpen ? <FolderOpen size={14} /> : <Folder size={14} />}</span>
            ) : (
              <button className="snd-play" aria-label={playing === e.path ? "Stop" : "Play"} onClick={(ev) => (ev.stopPropagation(), void play(e.path))}>
                {playing === e.path ? <Pause size={13} /> : <Play size={13} />}
              </button>
            )}
            {renaming === e.path ? (
              <input
                autoFocus
                className="snd-new"
                defaultValue={e.dir ? e.name : e.name.replace(/\.[a-z0-9]+$/i, "")}
                onFocus={(ev) => ev.target.select()}
                onClick={(ev) => ev.stopPropagation()}
                onKeyDown={(ev) => {
                  if (ev.key === "Enter") ev.currentTarget.blur();
                  if (ev.key === "Escape") setRenaming(null);
                  ev.stopPropagation();
                }}
                onBlur={(ev) => void rename(e, ev.target.value)}
              />
            ) : (
              <span className="snd-name">{e.name}</span>
            )}
            <span className="snd-size">{e.dir ? soundsIn(e.path).length : kb(e.size)}</span>
            <button className="icon-btn snd-more" title="More (right click)" aria-label="More" onClick={(ev) => menu(ev, e)}><MoreHorizontal size={14} /></button>
            {e.dir && <ChevronRight size={13} className={"chev" + (isOpen ? " open" : "")} />}
          </div>
          {isOpen && renderDir(e.path, depth + 1)}
        </div>
      );
    });

  const empty = lib && lib.entries.length === 0;
  const files = filesOf(sel);
  return (
    <div className="snd-lib">
      <div className="snd-head">
        <h3>Your sounds</h3>
        <button className="icon-btn" title={`New folder${cur ? ` in ${cur}` : ""}`} aria-label="New folder" onClick={() => setNewDir("")}><FolderPlus size={16} /></button>
        <button className="icon-btn" title={`Add sound files${cur ? ` to ${cur}` : ""}`} aria-label="Add sound files" onClick={addFiles}><Plus size={17} /></button>
      </div>
      {newDir !== null && (
        <input
          autoFocus
          className="snd-new"
          placeholder={`Folder name${cur ? ` (in ${cur})` : ""}`}
          value={newDir}
          onChange={(e) => setNewDir(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter") void makeDir(newDir);
            if (e.key === "Escape") setNewDir(null);
          }}
          onBlur={() => void makeDir(newDir)}
        />
      )}
      <div
        className={"snd-tree" + (over === "" ? " over" : "")}
        tabIndex={0}
        {...dropProps("")}
        onClick={(e) => {
          if (e.target === e.currentTarget) (setCur(""), setSel(new Set()));
        }}
        onKeyDown={(e) => {
          if ((e.target as HTMLElement).tagName === "INPUT") return;
          if (e.key === "Delete" && sel.size) void del([...sel]);
          else if (e.key === "Escape") setSel(new Set());
          else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "a") setSel(new Set(visible));
          else return;
          e.preventDefault();
        }}
      >
        {empty ? (
          <div className="snd-empty">
            <Music size={26} />
            <b>Drop your sounds here</b>
            <span>Then drag one onto a voiceline to use it.</span>
            <button onClick={addFiles}><Plus size={15} /> Add sounds</button>
          </div>
        ) : (
          renderDir("", 0)
        )}
      </div>
      {files.length > 0 && useOn && (
        <button className="primary snd-use" disabled={busy} onClick={() => onUse(files)} title="Several sounds are dealt out in order">
          Use {files.length === 1 ? "this sound" : `${files.length} sounds`} on {useOn}
        </button>
      )}
    </div>
  );
}
