import { AUDIO_FILTERS } from "../lib/audioFiles";
import { useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import { ChevronRight, Folder, FolderOpen, FolderPlus, Music, Pause, Play, Plus, Trash2 } from "lucide-react";

/** dataTransfer type of sounds dragged out of the library: JSON array of absolute paths. */
export const SOUND_MIME = "application/x-df-sounds";
/** dataTransfer type of a library entry being moved inside the library: its relative path. */
const MOVE_MIME = "application/x-df-sound-move"; // JSON array of relative paths

type Entry = { path: string; name: string; dir: boolean; size: number };
type Lib = { root: string; entries: Entry[] };

const parentOf = (p: string) => (p.includes("/") ? p.slice(0, p.lastIndexOf("/")) : "");
const kb = (b: number) => (b > 1048576 ? (b / 1048576).toFixed(1) + " MB" : Math.max(1, Math.round(b / 1024)) + " KB");

/**
 * Your own sounds, kept by Deadforge in folders. Drag a sound (or a whole folder) onto a voiceline,
 * a take or a branch to use it; drop files from the desktop here to add them.
 */
export default function SoundLibrary({ onNote }: { onNote: (ok: boolean, text: string) => void }) {
  const [lib, setLib] = useState<Lib | null>(null);
  const [openDirs, setOpenDirs] = useState<Set<string>>(new Set([""]));
  const [cur, setCur] = useState(""); // folder new things go into
  const [newDir, setNewDir] = useState<string | null>(null);
  const [over, setOver] = useState<string | null>(null);
  const [playing, setPlaying] = useState<string | null>(null);
  const [confirmDel, setConfirmDel] = useState<string | null>(null);
  // Picked entries (click, Ctrl+click, Shift+click for a range), and where a Shift range starts.
  const [sel, setSel] = useState<Set<string>>(new Set());
  const anchor = useRef<string | null>(null);
  const audio = useRef<HTMLAudioElement | null>(null);

  const load = () =>
    invoke<Lib>("sounds_list")
      .then(setLib)
      .catch((e) => onNote(false, String(e)));
  useEffect(() => {
    void load();
    return () => audio.current?.pause();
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
  /** Click on an entry: Shift picks the range from the last click, Ctrl adds or removes one. */
  const pick = (ev: React.MouseEvent, path: string) => {
    if (ev.shiftKey && anchor.current && visible.includes(anchor.current)) {
      const [a, b] = [visible.indexOf(anchor.current), visible.indexOf(path)].sort((x, y) => x - y);
      const range = visible.slice(a, b + 1);
      setSel((s) => (ev.ctrlKey || ev.metaKey ? new Set([...s, ...range]) : new Set(range)));
      return;
    }
    anchor.current = path;
    if (ev.ctrlKey || ev.metaKey) {
      setSel((s) => {
        const n = new Set(s);
        if (n.has(path)) n.delete(path);
        else n.add(path);
        return n;
      });
    } else setSel(new Set([path]));
  };

  const abs = (rel: string) => (lib ? `${lib.root}\\${rel.replace(/\//g, "\\")}` : rel);
  /** Every sound in a folder (and its subfolders), as absolute paths. */
  const soundsIn = (dir: string): string[] =>
    (lib?.entries ?? []).filter((e) => !e.dir && (dir === "" || e.path.startsWith(dir + "/"))).map((e) => abs(e.path));

  async function play(rel: string) {
    if (playing === rel) {
      audio.current?.pause();
      setPlaying(null);
      return;
    }
    audio.current?.pause();
    try {
      const buf = await invoke<ArrayBuffer>("sounds_read", { path: rel });
      const a = new Audio(URL.createObjectURL(new Blob([buf])));
      a.onended = () => setPlaying(null);
      audio.current = a;
      setPlaying(rel);
      await a.play();
    } catch (e) {
      onNote(false, String(e));
      setPlaying(null);
    }
  }

  async function addFiles() {
    const files = await open({ multiple: true, title: "Add sounds", filters: AUDIO_FILTERS });
    if (!files) return;
    const list = Array.isArray(files) ? files : [files];
    try {
      const { added: n, refused = [] } = await invoke<{ added: number; refused?: string[] }>("sounds_import", { dir: cur, paths: list });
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
      await invoke("sounds_mkdir", { path: p });
      setOpenDirs((s) => new Set(s).add(cur).add(p));
      setCur(p);
      void load();
    } catch (e) {
      onNote(false, String(e));
    }
  }
  async function del(rel: string) {
    setConfirmDel(null);
    // Deleting one of the picked entries deletes all of them.
    const list = sel.has(rel) ? [...sel] : [rel];
    try {
      // Folders last-first so a folder and its own files don't trip over each other.
      for (const p of list.sort((a, b) => b.length - a.length)) {
        await invoke("sounds_delete", { path: p }).catch(() => {});
        if (cur === p || cur.startsWith(p + "/")) setCur("");
      }
      setSel(new Set());
      void load();
    } catch (e) {
      onNote(false, String(e));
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
            await invoke("sounds_move", { path: p, toDir: dir });
            n++;
          }
          if (n) onNote(true, `Moved ${n} item${n === 1 ? "" : "s"} to ${dir || "the top"}.`);
          setSel(new Set());
        } else {
          let n = 0;
          const failed: string[] = [];
          for (const f of files) {
            try {
              await invoke("sounds_add", await f.arrayBuffer(), { headers: { "x-name": encodeURIComponent(f.name), "x-dir": encodeURIComponent(dir) } });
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
    if (!sel.has(entry.path)) {
      setSel(new Set([entry.path]));
      anchor.current = entry.path;
    }
    const byPath = new Map((lib?.entries ?? []).map((x) => [x.path, x]));
    const paths = [...new Set(group.flatMap((p) => (byPath.get(p)?.dir ? soundsIn(p) : [abs(p)])))];
    e.dataTransfer.setData(SOUND_MIME, JSON.stringify(paths));
    e.dataTransfer.setData(MOVE_MIME, JSON.stringify(group));
    e.dataTransfer.setData("text/plain", group.length > 1 ? `${group.length} items` : entry.name);
    e.dataTransfer.effectAllowed = "copyMove";
  };

  const renderDir = (dir: string, depth: number): React.ReactNode =>
    (children.get(dir) ?? []).map((e) => {
      const pad = { paddingLeft: 4 + depth * 12 };
      if (e.dir) {
        const isOpen = openDirs.has(e.path);
        const n = soundsIn(e.path).length;
        return (
          <div key={e.path}>
            <div
              className={"snd-row dir" + (cur === e.path ? " cur" : "") + (sel.has(e.path) ? " picked" : "") + (over === e.path ? " over" : "")}
              style={pad}
              draggable
              onDragStart={(ev) => drag(ev, e)}
              {...dropProps(e.path)}
              onClick={(ev) => {
                pick(ev, e.path);
                if (ev.shiftKey || ev.ctrlKey || ev.metaKey) return;
                setCur(e.path);
                setOpenDirs((s) => {
                  const x = new Set(s);
                  if (x.has(e.path)) x.delete(e.path);
                  else x.add(e.path);
                  return x;
                });
              }}
              title="Drag the folder onto a branch or line to use all its sounds"
            >
              <ChevronRight size={12} className={"chev" + (isOpen ? " open" : "")} />
              {isOpen ? <FolderOpen size={13} /> : <Folder size={13} />}
              <span className="snd-name">{e.name}</span>
              <span className="muted small">{n}</span>
              {confirmDel === e.path ? (
                <button className="small-btn danger" onClick={(ev) => (ev.stopPropagation(), void del(e.path))}>Delete all?</button>
              ) : (
                <button className="snd-x" title="Delete folder" onClick={(ev) => (ev.stopPropagation(), setConfirmDel(e.path))}><Trash2 size={12} /></button>
              )}
            </div>
            {isOpen && renderDir(e.path, depth + 1)}
          </div>
        );
      }
      return (
        <div
          key={e.path}
          className={"snd-row" + (sel.has(e.path) ? " picked" : "")}
          style={pad}
          draggable
          onDragStart={(ev) => drag(ev, e)}
          onClick={(ev) => pick(ev, e.path)}
          title="Drag onto a voiceline, a take or a branch. Shift+click picks a range, Ctrl+click adds one."
        >
          <button className="snd-play" onClick={(ev) => (ev.stopPropagation(), void play(e.path))}>{playing === e.path ? <Pause size={12} /> : <Play size={12} />}</button>
          <Music size={12} className="muted" />
          <span className="snd-name">{e.name}</span>
          <span className="muted small">{kb(e.size)}</span>
          {confirmDel === e.path ? (
            <button className="small-btn danger" onClick={(ev) => (ev.stopPropagation(), void del(e.path))}>{sel.has(e.path) && sel.size > 1 ? `Delete ${sel.size}?` : "Delete?"}</button>
          ) : (
            <button className="snd-x" title="Delete" onClick={(ev) => (ev.stopPropagation(), setConfirmDel(e.path))}><Trash2 size={12} /></button>
          )}
        </div>
      );
    });

  const empty = lib && lib.entries.length === 0;
  return (
    <div className="snd-lib">
      <div className="snd-head">
        <h3 className="sec-title">My sounds</h3>
        <button className="small-btn ghost" title={`New folder${cur ? ` in ${cur}` : ""}`} onClick={() => setNewDir("")}><FolderPlus size={13} /></button>
        <button className="small-btn ghost" title={`Add sound files${cur ? ` to ${cur}` : ""}`} onClick={addFiles}><Plus size={13} /></button>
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
      <div className={"snd-tree" + (over === "" ? " over" : "")} {...dropProps("")} onClick={(e) => {
          if (e.target === e.currentTarget) {
            setCur("");
            setSel(new Set());
          }
        }}>
        {empty ? (
          <p className="muted small snd-empty">Drop mp3s here (or press +). Make folders to sort them, then drag a sound onto any line to use it.</p>
        ) : (
          renderDir("", 0)
        )}
      </div>
      {sel.size > 1 && (
        <p className="muted small">
          {sel.size} picked: drag them onto a folder to move, or onto a line or branch to use them.{" "}
          <button className="small-btn ghost" onClick={() => setSel(new Set())}>clear</button>
        </p>
      )}
      {cur && <p className="muted small">New sounds go into <b>{cur}</b>. <button className="small-btn ghost" onClick={() => setCur("")}>top</button></p>}
    </div>
  );
}
