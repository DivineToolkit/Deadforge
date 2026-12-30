import GameTest from "../components/GameTest";
import { AUDIO_FILTERS } from "../lib/audioFiles";
import SoundLibrary, { SOUND_MIME } from "../components/SoundLibrary";
import HeroFace from "../components/HeroFace";
import { openMenu, type MenuItem } from "../components/ContextMenu";
import { toast } from "../lib/toast";
import { AudioLines, ChevronDown, ChevronRight, Copy, Download, FolderInput, MoreHorizontal, Pause, Play, Repeat, RotateCcw, Search, SkipBack, SkipForward, Upload, Volume2, VolumeX, X } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { invokeGroup, useExternalEdits } from "../lib/edits";
import { editCall } from "../lib/editCall";
import { packNotes } from "../lib/pack";
import { noted, wasCancelled } from "../lib/jobs";
import { useSaidHere } from "../lib/saidHere";
import { alsoWords, groupWords, replacePlan, rowAlso, takes, takesOf, type Branch } from "../lib/voiceAsk";
import type { LineTakes } from "../lib/commands.gen";
import { whyEmpty } from "../lib/voiceEmpty";
import { heroLabel, rememberedHero, rememberHero, useHeroNames } from "../lib/heroes";
import { confirm, open as openDialog, save as saveDialog } from "@tauri-apps/plugin-dialog";
import type {
  Facet,
  VoiceFacets,
  VoiceFilter,
  VoiceInfo,
  VoiceLine,
  VoicePage,
  VoiceTreeGroup,
} from "../types";
import { grouped } from "../lib/numbers";

const PAGE = 200;

const EMPTY: VoiceFilter = {
  hero: null,
  category: null,
  perspective: null,
  group: null,
  sub: null,
  topic: null,
  edited: null,
  origin: null,
  text: "",
  min_duration: null,
  max_duration: null,
  only_with_clips: true,
};

function dur(d: number | null) {
  return d == null ? "–" : d.toFixed(1) + "s";
}

type Now = { line: VoiceLine; clip: string } | null;

/** "power1" -> "Power 1", "power4" -> "Power 4 (ult)", "ping" -> "Pings", "kill" -> "Kill". */
function groupName(id: string) {
  const m = /^power(\d+)$/.exec(id);
  if (m) return `Power ${m[1]}${m[1] === "4" ? " (ult)" : ""}`;
  if (id === "ping") return "Pings";
  return id.charAt(0).toUpperCase() + id.slice(1);
}

/** Ping subtrees, in the order the backend gives them. */
const PING_SUBS: [string, string][] = [
  ["abilities", "Abilities & ult ready"],
  ["items", "Items"],
  ["lanes", "Lanes (yellow/blue/green)"],
  ["enemies", "Enemies"],
  ["allies", "Allies"],
  ["commands", "Commands"],
  ["chat", "Chat (gg, thanks, sorry…)"],
];
const subName = (id: string) => PING_SUBS.find(([k]) => k === id)?.[1] ?? id;

/** The line of a drop target and its takes are kept on the element as JSON, so a file dropped anywhere on it finds them. */
const DROP_ATTR = "data-drop-clips";
/** A tree branch as a drop target: JSON of { patch: filter fields, name }. */
const BRANCH_ATTR = "data-drop-branch";

/** Said instead of an error; it also keeps the page from reading again by itself. */
const READ_CANCELLED = "Reading the voicelines was cancelled.";

export default function Voicelines({ active, epoch }: { active: boolean; epoch: number }) {
  const [facets, setFacets] = useState<VoiceFacets | null>(null);
  const [info, setInfo] = useState<VoiceInfo | null>(null);
  const [loadError, setLoadError] = useState("");
  const [loading, setLoading] = useState(false);

  const [filter, setFilter] = useState<VoiceFilter>(EMPTY);
  const [rows, setRows] = useState<VoiceLine[]>([]);
  const [matches, setMatches] = useState(0);
  // What the rows answer: an empty list says why only once it is the answer to the filter now.
  const [answered, setAnswered] = useState<{ facets: VoiceFacets; filter: VoiceFilter } | null>(null);
  const [openRow, setOpenRow] = useState<string | null>(null);

  // Clips the user edited (kept in memory until packed): clip -> true if muted, false if replaced.
  const [edited, setEdited] = useState<Map<string, boolean>>(new Map());
  const [note, setNote] = useState<{ ok: boolean; text: string } | null>(null);
  const [onlyEdits, setOnlyEdits] = useState(false);
  const [busy, setBusy] = useState(false);
  const said = useSaidHere(active);
  useEffect(() => {
    said.showing("pack", note?.text);
  }, [note]);

  const [now, setNow] = useState<Now>(null);
  const [playError, setPlayError] = useState("");
  const [autoNext, setAutoNext] = useState(false);
  const [volume, setVolume] = useState(() => Number(localStorage.getItem("df.voice.volume") ?? 0.9));
  const listRef = useRef<HTMLDivElement>(null);
  const [cursor, setCursor] = useState<string | null>(null); // row the keyboard is on
  useEffect(() => {
    if (audio.current) audio.current.volume = volume;
    localStorage.setItem("df.voice.volume", String(volume));
  }, [volume]);
  const [time, setTime] = useState({ t: 0, d: 0, playing: false });
  const audio = useRef<HTMLAudioElement | null>(null);
  const urlRef = useRef<string | null>(null);
  const heroNames = useHeroNames();
  const playToken = useRef(0);

  const applyInfo = useCallback((i: VoiceInfo) => {
    setInfo(i);
    setFacets(i.facets);
    editCall("voice_edits").then((l) => setEdited(new Map(l.map((e) => [e.clip, e.muted])))).catch(() => {});
  }, []);
  const refreshEdits = () =>
    editCall("voice_edits").then((l) => setEdited(new Map(l.map((e) => [e.clip, e.muted]))));
  useExternalEdits(() => {
    setNote(null);
    said.forget("voice_mute", "voice_replace");
    setPlayError("");
    void refreshEdits().catch(() => {});
  });

  // List or tree view. In the tree, open groups/topics and the lines loaded for each topic.
  const [view, setView] = useState<"list" | "tree">("list");
  const [tree, setTree] = useState<VoiceTreeGroup[] | null>(null);
  const [openGroups, setOpenGroups] = useState<Set<string>>(new Set());
  const [topicRows, setTopicRows] = useState<Map<string, VoicePage>>(new Map());
  // Drag-and-drop: the line (or take) under the cursor while a file is dragged.
  const [dropOver, setDropOver] = useState<string | null>(null);
  const [dragging, setDragging] = useState(false);
  const editKey = filter.edited ? edited : null;

  const fail = (e: unknown) => setNote({ ok: false, text: String(e) });
  const label = (hero: string) => heroLabel(hero, heroNames);
  const fileName = (p: string) => p.split(/[\\/]/).pop() ?? p;

  /** Replace clips (one take, or every take of a line) with a sound file. Asks for the file if none is given. */
  async function replaceClips(line: LineTakes, file?: string) {
    const { clips } = line;
    let picked: string | null = file ?? null;
    if (!picked) {
      const p = await openDialog({
        multiple: false,
        title: "Pick the new audio (MP3, WAV, OGG, FLAC or M4A)",
        filters: AUDIO_FILTERS,
      });
      if (typeof p !== "string") return;
      picked = p;
    }
    setBusy(true);
    setNote(null);
    try {
      const also = await rowAlso(countLine, line, label);
      const r = await editCall("voice_replace", {
        clips,
        audioPath: picked,
      });
      setEdited((s) => {
        const n = new Map(s);
        clips.forEach((c) => n.set(c, false));
        return n;
      });
      const what = clips.length === 1 ? fileName(clips[0]) : `${clips.length} takes`;
      setNote({ ok: true, text: `${what} replaced by ${fileName(picked)} (${r.duration.toFixed(1)}s). Play it to check, then pack.${also}` });
    } catch (e) {
      fail(e);
    } finally {
      setBusy(false);
    }
  }

  async function revertClips(clips: string[]) {
    try {
      await invokeGroup("undo voiceline", async (call) => {
        for (const clip of clips) await call("voice_revert", { clip });
      });
    } catch (e) {
      fail(e);
      // The clips before the failed one are reverted.
      await refreshEdits().catch(() => {});
      return;
    }
    setEdited((s) => {
      const n = new Map(s);
      clips.forEach((c) => n.delete(c));
      return n;
    });
    setNote({ ok: true, text: `${clips.length === 1 ? fileName(clips[0]) : clips.length + " takes"} back to the original.` });
  }

  /** Mute or unmute clips (a take or a line). */
  async function muteClips(line: LineTakes, mute: boolean) {
    setBusy(true);
    setNote(null);
    try {
      const also = mute ? await rowAlso(countLine, line, label, true) : "";
      const n = await editCall("voice_mute_clips", { clips: line.clips, mute });
      await refreshEdits();
      setNote({ ok: true, text: `${mute ? "Muted" : "Unmuted"} ${takes(n)}.${n ? also : ""}` });
    } catch (e) {
      fail(e);
    } finally {
      setBusy(false);
    }
  }

  const countLine = (line: LineTakes) => editCall("voice_search", { filter: EMPTY, offset: 0, limit: 0, line });
  const countLines = (where: VoiceFilter) => editCall("voice_search", { filter: where, offset: 0, limit: 0 });

  /** Mute or unmute a whole tree branch: every line that passes the filter plus the branch. */
  async function muteBranch(patch: Partial<VoiceFilter>, name: string, mute: boolean) {
    const where = groupWords(filter, { patch, name }, label);
    setBusy(true);
    // Muting is a job, shown in the strip.
    setNote(mute ? null : { ok: true, text: `Unmuting ${where}…` });
    try {
      const lines = { ...filter, ...patch };
      // Before the change: a filter by edits passes other lines after it.
      const also = mute ? alsoWords((await countLines(lines)).touched?.also ?? [], label, true) : "";
      const n = await editCall("voice_mute_matching", { filter: lines, mute });
      await refreshEdits();
      setNote({ ok: true, text: `${mute ? "Muted" : "Unmuted"} ${takes(n)} in ${where}.${n && also ? " " + also : ""}` });
    } catch (e) {
      said.ended("voice_mute", e);
      if (wasCancelled(e)) setNote({ ok: true, text: "Muting cancelled." });
      else fail(e);
    } finally {
      setBusy(false);
    }
  }

  async function saveClip(clip: string) {
    const out = await saveDialog({
      defaultPath: fileName(clip).replace(/\.vsnd_c$/, ".mp3"),
      filters: [{ name: "MP3", extensions: ["mp3"] }],
    });
    if (!out) return;
    try {
      await editCall("voice_save_clip", { clip, outPath: out });
      setNote({ ok: true, text: `Saved ${out}` });
    } catch (e) {
      fail(e);
    }
  }

  async function packVpk() {
    const out = await saveDialog({
      title: "Save the VPK (name must end with _dir.vpk)",
      defaultPath: "pak99_dir.vpk",
      filters: [{ name: "VPK", extensions: ["vpk"] }],
    });
    if (!out) return;
    setBusy(true);
    setNote(null);
    try {
      const r = await editCall("pack_vpk", {
        output: out,
        onlyEdits,
      });
      setNote({
        ok: true,
        text: `Packed ${grouped(r.files)} file(s), ${grouped(r.edited)} edited file(s), ${(r.bytes / 1024 / 1024).toFixed(1)} MB: ${r.path}.${packNotes(r)} Copy it into Deadlock's game/citadel/addons folder.`,
      });
    } catch (e) {
      if (wasCancelled(e)) {
        noted("pack", "cancelled", e);
        setNote({ ok: true, text: "Pack cancelled." });
      } else {
        said.ended("pack", e);
        fail(e);
      }
    } finally {
      setBusy(false);
    }
  }

  /** Change which heroes are listed (mod VPKs). */
  const setScope = (heroes: string[]) =>
    editCall("voice_set_scope", { heroes })
      .then((i) => {
        applyInfo(i);
        setFilter((f) => ({ ...f, hero: null, topic: null }));
      })
      .catch((e) => setLoadError(String(e)));

  const load = useCallback(() => {
    setLoading(true);
    setLoadError("");
    editCall("voice_open")
      .then((i) => {
        const last = i.scope?.length === 0 ? rememberedHero(i.all_heroes.map((h) => h.id), i.detected, heroNames) : null;
        return last ? editCall("voice_set_scope", { heroes: [last] }) : i;
      })
      .then(applyInfo)
      .catch((e) => {
        said.ended("voice_open", e);
        setLoadError(wasCancelled(e) ? READ_CANCELLED : String(e));
      })
      .finally(() => setLoading(false));
  }, [applyInfo]);

  // The opened VPK (or its game layer) changed: drop the old index and rows.
  const seenEpoch = useRef(epoch);
  useEffect(() => {
    if (seenEpoch.current === epoch) return;
    seenEpoch.current = epoch;
    said.forget("voice_open", "voice_mute", "voice_replace");
    setFacets(null);
    setInfo(null);
    setEdited(new Map());
    setTree(null);
    setTopicRows(new Map());
    setOpenGroups(new Set());
    setNote(null);
    setRows([]);
    setMatches(0);
    setOpenRow(null);
    setLoadError("");
    setFilter(EMPTY);
  }, [epoch]);

  // Load the index the first time the page is shown.
  useEffect(() => {
    if (active && !facets && !loading && !loadError) load();
  }, [active, facets, loading, loadError, load]);

  // Re-query when the filter changes (text is debounced).
  useEffect(() => {
    if (!facets) return;
    let live = true;
    const h = setTimeout(() => {
      editCall("voice_search", { filter, offset: 0, limit: PAGE })
        .then((p) => {
          if (!live) return;
          setRows(p.rows);
          setAnswered({ facets, filter });
          setMatches(p.matches);
        })
        .catch((e) => live && setLoadError(String(e)));
    }, filter.text ? 180 : 0);
    return () => {
      live = false;
      clearTimeout(h);
    };
  }, [facets, filter, editKey]);

  // With the "your edits" filter on, lists follow edits as they happen.
  // Tree view: group/topic counts for the current filter. Loaded topic rows are dropped when the filter changes.
  useEffect(() => {
    setTopicRows(new Map());
    if (!facets || view !== "tree") return;
    let live = true;
    const h = setTimeout(() => {
      editCall("voice_tree", { filter })
        .then((t) => live && setTree(t))
        .catch((e) => live && setLoadError(String(e)));
    }, filter.text ? 180 : 0);
    return () => {
      live = false;
      clearTimeout(h);
    };
  }, [facets, filter, view, editKey]);

  const branchKey = (patch: Partial<VoiceFilter>) => JSON.stringify(patch);
  const toggleBranch = (key: string, load?: Partial<VoiceFilter>) => {
    setOpenGroups((s) => {
      const n = new Set(s);
      if (n.has(key)) n.delete(key);
      else n.add(key);
      return n;
    });
    if (load && !topicRows.has(key)) {
      editCall("voice_search", { filter: { ...filter, ...load }, offset: 0, limit: 1000 })
        .then((p) => setTopicRows((m) => new Map(m).set(key, p)))
        .catch((e) => setLoadError(String(e)));
    }
  };

  // Drop an audio file on a line (all its takes) or on one take to replace it.
  const activeRef = useRef(active);
  activeRef.current = active;
  /** Files dropped on a target (see targetAt below). */
  async function onDrop(target: string, paths: string[]) {
    if (target.startsWith("c:")) {
      const line = JSON.parse(target.slice(2)) as LineTakes;
      const { clips } = line;
      if (paths.length === 1 || clips.length === 1) {
        if (paths.length > 1) setNote({ ok: false, text: "One take holds one file: used the first one." });
        return replaceClips(line, paths[0]);
      }
      return spread({ line }, paths, takes(clips.length));
    }
    const b = JSON.parse(target.slice(2)) as Branch;
    try {
      const { where, question } = await replacePlan(countLines, filter, b, paths.length, label);
      if (!question) return setNote({ ok: false, text: "No line there has a sound to replace." });
      if (await confirm(question)) return spread({ filter: where }, paths, groupWords(filter, b, label));
    } catch (e) {
      fail(e);
    }
  }

  /** Deal several files over lines in shuffled order (each file used about equally). */
  async function spread(where: { line: LineTakes } | { filter: VoiceFilter }, paths: string[], name: string) {
    setBusy(true);
    setNote(null);
    try {
      const line = "line" in where ? where.line : null;
      const also = line ? await rowAlso(countLine, line, label) : "";
      const r = await editCall("voice_replace_spread", {
        clips: line?.clips ?? null,
        filter: "filter" in where ? where.filter : null,
        audioPaths: paths,
      });
      await refreshEdits();
      setNote({
        ok: true,
        text:
          r.files === 1
            ? `Replaced ${takes(r.clips)} in ${name} with ${fileName(paths[0])}.${also}`
            : `Replaced ${takes(r.clips)} in ${name} with ${r.files} files in random order (each file used at most ${r.max_uses} time${r.max_uses === 1 ? "" : "s"}).${also}`,
      });
    } catch (e) {
      said.ended("voice_replace", e);
      if (wasCancelled(e)) setNote({ ok: true, text: "Replacing cancelled." });
      else fail(e);
    } finally {
      setBusy(false);
    }
  }

  /** Put every edit in a branch back to the original. */
  async function resetBranch(patch: Partial<VoiceFilter>, name: string) {
    try {
      const n = await editCall("voice_revert_matching", { filter: { ...filter, ...patch } });
      await refreshEdits();
      setNote({ ok: true, text: `${groupWords(filter, { patch, name }, label)}: ${takes(n)} back to the original.` });
    } catch (e) {
      fail(e);
    }
  }

  const dropRef = useRef(onDrop);
  dropRef.current = onDrop;
  // Files dragged in from the desktop. The browser's own drag events say exactly which element is
  // under the cursor (no screen-position maths, which went wrong with Windows display scaling).
  // The files' bytes are copied to a temp file in the backend, then used like a picked file.
  useEffect(() => {
    // The drop target: "c:" + takes JSON (a line or take), or "b:" + branch JSON.
    const targetOf = (node: EventTarget | null) => {
      const el = node instanceof Element ? node.closest(`[${DROP_ATTR}],[${BRANCH_ATTR}]`) : null;
      if (!el) return null;
      const c = el.getAttribute(DROP_ATTR);
      return c != null ? "c:" + c : "b:" + el.getAttribute(BRANCH_ATTR);
    };
    const hasLib = (e: DragEvent) => !!e.dataTransfer && [...e.dataTransfer.types].includes(SOUND_MIME);
    const hasFiles = (e: DragEvent) => !!e.dataTransfer && ([...e.dataTransfer.types].includes("Files") || hasLib(e));
    const over = (e: DragEvent) => {
      if (!hasFiles(e)) return;
      e.preventDefault(); // never let the window open the file
      if (!activeRef.current) {
        if (e.dataTransfer) e.dataTransfer.dropEffect = "none";
        return;
      }
      const t = targetOf(e.target);
      if (e.dataTransfer) e.dataTransfer.dropEffect = t ? "copy" : "none";
      setDragging(true);
      setDropOver(t);
    };
    const leave = (e: DragEvent) => {
      if (e.relatedTarget == null) {
        setDragging(false);
        setDropOver(null);
      }
    };
    const drop = async (e: DragEvent) => {
      if (!hasFiles(e)) return;
      e.preventDefault();
      setDragging(false);
      setDropOver(null);
      if (!activeRef.current) return;
      const t = targetOf(e.target);
      if (hasLib(e)) {
        // Sounds dragged out of "My sounds": already files on disk.
        let paths: string[] = [];
        try {
          paths = JSON.parse(e.dataTransfer?.getData(SOUND_MIME) || "[]");
        } catch {
          /* bad data */
        }
        if (!paths.length) return setNote({ ok: false, text: "That folder has no sounds in it yet." });
        if (!t) return setNote({ ok: false, text: "Drop it onto a voiceline, one of its takes, or a branch in the Tree view." });
        try {
          await dropRef.current(t, paths);
        } catch (err) {
          setNote({ ok: false, text: String(err) });
        }
        return;
      }
      const files = [...(e.dataTransfer?.files ?? [])];
      if (!files.length) return;
      if (!t) {
        setNote({ ok: false, text: "Drop files onto a voiceline, one of its takes, or a branch in the Tree view." });
        return;
      }
      try {
        const paths: string[] = [];
        for (const f of files) {
          const ext = (/\.([a-z0-9]{1,5})$/i.exec(f.name)?.[1] ?? "bin").toLowerCase();
          paths.push(await editCall("voice_stage_file", await f.arrayBuffer(), { headers: { "x-ext": ext } }));
        }
        await dropRef.current(t, paths);
      } catch (err) {
        setNote({ ok: false, text: String(err) });
      }
    };
    window.addEventListener("dragover", over);
    window.addEventListener("dragenter", over);
    window.addEventListener("dragleave", leave);
    window.addEventListener("drop", drop);
    return () => {
      window.removeEventListener("dragover", over);
      window.removeEventListener("dragenter", over);
      window.removeEventListener("dragleave", leave);
      window.removeEventListener("drop", drop);
    };
  }, []);

  const more = () =>
    editCall("voice_search", { filter, offset: rows.length, limit: PAGE })
      .then((p) => setRows((r) => [...r, ...p.rows]))
      .catch((e) => setLoadError(String(e)));

  // One audio element for the whole page.
  useEffect(() => {
    const a = new Audio();
    audio.current = a;
    a.volume = Number(localStorage.getItem("df.voice.volume") ?? 0.9);
    const sync = () => setTime({ t: a.currentTime, d: isFinite(a.duration) ? a.duration : 0, playing: !a.paused && !a.ended });
    a.addEventListener("timeupdate", sync);
    a.addEventListener("play", sync);
    a.addEventListener("pause", sync);
    a.addEventListener("loadedmetadata", sync);
    return () => {
      a.pause();
      a.src = "";
      if (urlRef.current) URL.revokeObjectURL(urlRef.current);
    };
  }, []);

  const play = useCallback(async (line: VoiceLine, clip: string) => {
    const a = audio.current;
    if (!a) return;
    const token = ++playToken.current;
    setPlayError("");
    setNow({ line, clip });
    try {
      const buf = await editCall("voice_audio", { clip });
      if (token !== playToken.current) return; // user clicked something else
      if (urlRef.current) URL.revokeObjectURL(urlRef.current);
      urlRef.current = URL.createObjectURL(new Blob([buf], { type: "audio/mpeg" }));
      a.src = urlRef.current;
      await a.play();
    } catch (e) {
      if (token === playToken.current) setPlayError(`${clip.split("/").pop()}: ${String(e)}`);
    }
  }, []);

  // Optionally continue with the next row when a clip ends.
  useEffect(() => {
    const a = audio.current;
    if (!a) return;
    const onEnd = () => {
      if (!autoNext || !now) return;
      const i = rows.findIndex((r) => r.event === now.line.event);
      const next = rows.slice(i + 1).find((r) => r.clips.length);
      if (next) play(next, next.clips[0]);
    };
    a.addEventListener("ended", onEnd);
    return () => a.removeEventListener("ended", onEnd);
  }, [autoNext, now, rows, play]);

  const toggle = () => {
    const a = audio.current;
    if (!a || !now) return;
    if (a.paused) void a.play();
    else a.pause();
  };

  /** The line before or after the one playing. */
  const skip = (by: 1 | -1) => {
    let i = rows.findIndex((r) => r.event === now?.line.event && r.source === now.line.source);
    for (i += by; i >= 0 && i < rows.length; i += by)
      if (rows[i].clips.length) return void play(rows[i], rows[i].clips[0]);
  };
  const rowId = (r: VoiceLine, scope = "") => scope + "|" + r.event + r.source;
  /** Arrows walk the list, Space plays, Enter opens, M mutes, R replaces. */
  const onKeys = (e: React.KeyboardEvent) => {
    if (/^(INPUT|SELECT|BUTTON|TEXTAREA)$/.test((e.target as HTMLElement).tagName) || e.ctrlKey || e.metaKey || e.altKey || view !== "list") return;
    const i = rows.findIndex((r) => rowId(r) === cursor);
    const r = rows[i];
    const k = e.key.toLowerCase();
    if (k === "arrowdown" || k === "arrowup") {
      const j = Math.max(0, Math.min(rows.length - 1, i + (k === "arrowdown" ? 1 : -1)));
      if (!rows[j]) return;
      setCursor(rowId(rows[j]));
      listRef.current?.querySelector(`[data-row="${CSS.escape(rowId(rows[j]))}"]`)?.scrollIntoView({ block: "nearest" });
    } else if (k === " ") {
      if (r?.clips.length && r.event !== now?.line.event) void play(r, r.clips[0]);
      else toggle();
    } else if (!r) return;
    else if (k === "enter") setOpenRow((o) => (o === cursor ? null : cursor));
    else if (k === "m" && r.clips.length && !busy) void muteClips(takesOf(r), !r.clips.every((c) => edited.get(c) === true));
    else if (k === "r" && r.clips.length && !busy) void replaceClips(takesOf(r));
    else return;
    e.preventDefault();
  };
  const rowMenu = (e: React.MouseEvent, r: VoiceLine) => {
    const muted = r.clips.length > 0 && r.clips.every((c) => edited.get(c) === true);
    const changed = r.clips.filter((c) => edited.has(c));
    const n = r.clips.length;
    const items: MenuItem[] = [
      { title: r.label || r.event },
      { label: "Play", icon: Play, keys: "Space", off: !n, run: () => void play(r, r.clips[0]) },
      { label: n > 1 ? `Replace all ${n} takes…` : "Replace…", icon: Upload, keys: "R", off: !n || busy, run: () => void replaceClips(takesOf(r)) },
      { label: muted ? "Unmute" : "Mute", icon: muted ? Volume2 : VolumeX, keys: "M", off: !n || busy, run: () => void muteClips(takesOf(r), !muted) },
      { label: "Back to the original", icon: RotateCcw, off: !changed.length, run: () => void revertClips(changed) },
      "line",
      { label: "Save as MP3…", icon: Download, off: !n, run: () => void saveClip(r.clips[0]) },
      { label: "Find lines like it", icon: Search, run: () => set({ text: "", hero: r.hero, group: r.group, sub: r.sub || null, topic: r.topic }) },
      { label: "Copy event name", icon: Copy, run: () => void navigator.clipboard?.writeText(r.event).then(() => toast("Copied")) },
    ];
    openMenu(e, items);
  };

  const set = (patch: Partial<VoiceFilter>) => setFilter((f) => ({ ...f, ...patch }));
  const num = (s: string) => (s.trim() === "" || isNaN(Number(s)) ? null : Number(s));

  if (loadError && !facets) {
    const stopped = loadError === READ_CANCELLED;
    return (
      <div className="vo-msg">
        <p className={stopped ? "muted" : "vfx-err"}>{loadError}</p>
        {!stopped && !loadError.includes("VPK Browser") && <p className="muted small">Open a VPK in the VPK Browser first (and a game VPK under it if it is a mod), then try again.</p>}
        <button onClick={load}>Try again</button>
      </div>
    );
  }
  if (!facets) return <p className="muted vo-msg">{loading ? "Reading voice files… (a few seconds)" : "…"}</p>;
  const otherIds = new Set(info?.others.map((h) => h.id));

  const chips = (list: Facet[], key: "category" | "perspective" | "origin") => (
    <div className="vo-chips">
      <button className={filter[key] == null ? "on" : ""} onClick={() => set({ [key]: null })}>
        all
      </button>
      {list.map((f) => (
        <button
          key={f.id}
          className={filter[key] === f.id ? "on" : ""}
          onClick={() => set({ [key]: filter[key] === f.id ? null : f.id })}
        >
          {f.id} <span className="muted">{f.count}</span>
        </button>
      ))}
    </div>
  );

  /** Header of a tree branch: open/close, counts, mute/unmute/reset, and a drop target for files. */
  const branchHead = (
    patch: Partial<VoiceFilter>,
    name: string,
    info: string,
    cls: string,
    loadsRows = false,
  ) => {
    const key = branchKey(patch);
    const open = openGroups.has(key);
    const drop: Branch = { patch, name };
    const dropJson = JSON.stringify(drop);
    const flip = () => toggleBranch(key, loadsRows ? patch : undefined);
    return (
      <div
        className={"vo-branch-head " + cls + (dropOver === "b:" + dropJson ? " drop" : "")}
        {...{ [BRANCH_ATTR]: dropJson }}
        title="Drop one or more audio files here to replace every line in this branch"
      >
        <button className="vo-twist" onClick={flip} aria-label={open ? "Close" : "Open"}>{open ? <ChevronDown size={14} /> : <ChevronRight size={14} />}</button>
        <span className="vo-branch-name" onClick={flip}>{name}</span>
        <span className="muted small">{info}</span>
        <button disabled={busy} title="Pick files to spread over every line here" onClick={() => pickForBranch(drop)}>
          Replace…
        </button>
        <button disabled={busy} title="Make every line here silent" onClick={() => muteBranch(patch, name, true)}>
          Mute
        </button>
        <button disabled={busy} title="Take the silence off every line here" onClick={() => muteBranch(patch, name, false)}>
          Unmute
        </button>
        <button disabled={busy} title="Undo every replace and mute here" onClick={() => resetBranch(patch, name)}>
          Reset
        </button>
      </div>
    );
  };

  /** "Replace…" on a branch: pick one or more files, then the same as dropping them. */
  async function pickForBranch(drop: Branch) {
    const picked = await openDialog({
      multiple: true,
      title: `Pick audio files for "${drop.name}" (several = spread in random order)`,
      filters: AUDIO_FILTERS,
    });
    const paths = Array.isArray(picked) ? picked : typeof picked === "string" ? [picked] : [];
    if (paths.length) await onDrop("b:" + JSON.stringify(drop), paths);
  }

  /** One voiceline row (with its takes when opened). `scope` keeps keys unique across tree branches. */
  const renderRow = (r: VoiceLine, scope: string) => {
    const sel = now?.line.event === r.event;
    const rowKey = scope + "|" + r.event + r.source;
    const open = openRow === rowKey;
    const lineDrop = JSON.stringify(takesOf(r));
    const allMuted = r.clips.length > 0 && r.clips.every((c) => edited.get(c) === true);
    const anyReplaced = r.clips.some((c) => edited.get(c) === false);
    const anyMuted = r.clips.some((c) => edited.get(c) === true);
    return (
      <div
        key={rowKey}
        data-row={rowKey}
        className={"vo-row" + (sel ? " sel" : "") + (cursor === rowKey ? " cur" : "") + (open ? " open" : "") + (allMuted ? " muted" : "") + (anyReplaced ? " replaced" : "") + (dropOver === "c:" + lineDrop ? " drop" : "")}
        onContextMenu={(e) => rowMenu(e, r)}
        {...(r.clips.length ? { [DROP_ATTR]: lineDrop } : {})}
      >
        <div className="vo-line" onClick={() => setCursor(rowKey)} onDoubleClick={() => r.clips.length && play(r, r.clips[0])}>
          <button
            className={"vo-play" + (sel && time.playing ? " on" : "")}
            disabled={!r.clips.length}
            title={r.clips.length ? "Play" : "No audio in this event"}
            onClick={() => (sel && time.playing ? toggle() : play(r, r.clips[0]))}
          >
            {sel && time.playing ? <Pause size={14} /> : <Play size={14} />}
          </button>
          <HeroFace hero={r.hero} size={30} />
          <div className="vo-text" onClick={() => setOpenRow(open ? null : rowKey)} title={r.event}>
            <span className="vo-label">{r.label || r.event}</span>
            <span className="vo-under">
              {r.hero ? heroLabel(r.hero, heroNames) : "Everyone"} · {groupName(r.group)} · {r.perspective}
              {r.clips.length > 1 && ` · ${r.clips.length} takes`}
            </span>
          </div>
          {facets.origins.length > 1 && r.origin === "mod" && <span className="tag">in your mod</span>}
          {anyReplaced && <span className="tag warn">replaced</span>}
          {anyMuted && <span className="tag muted-tag">muted</span>}
          <span className="vo-acts">
            <button disabled={busy || !r.clips.length} title="Replace with your own sound" onClick={() => replaceClips(takesOf(r))}>
              <Upload size={14} /> Replace
            </button>
            <button disabled={busy || !r.clips.length} title={allMuted ? "Unmute this line" : "Mute this line (every take)"} onClick={() => muteClips(takesOf(r), !allMuted)}>
              {allMuted ? <Volume2 size={14} /> : <VolumeX size={14} />}
            </button>
            <button title="More (or right click)" aria-label="More" onClick={(e) => rowMenu(e, r)}>
              <MoreHorizontal size={14} />
            </button>
          </span>
          <span className="muted small vo-dur">{dur(r.duration)}</span>
        </div>
        {sel && (
          <div className="vo-prog">
            <i style={{ width: `${time.d ? (time.t / time.d) * 100 : 0}%` }} />
          </div>
        )}
        {open && (
          <div className="vo-detail small">
            <div>
              event: <code>{r.event}</code>
            </div>
            <div className="muted">file: {r.source} ({r.origin === "mod" ? "in your VPK" : "from game VPK"})</div>
            {r.clips.length > 1 && (
              <div className="vo-clip">
                <span className="muted">all {r.clips.length} takes:</span>
                <button disabled={busy} onClick={() => replaceClips(takesOf(r))}>Replace all…</button>
                {r.clips.some((c) => edited.has(c)) && (
                  <button onClick={() => revertClips(r.clips.filter((c) => edited.has(c)))}>Undo all</button>
                )}
              </div>
            )}
            {r.clips.map((c) => {
              const takeDrop = JSON.stringify(takesOf(r, [c]));
              const st = edited.get(c);
              return (
                <div key={c} className={"vo-clip" + (dropOver === "c:" + takeDrop ? " drop" : "")} {...{ [DROP_ATTR]: takeDrop }}>
                  <button className="vo-play" title="Play this take" onClick={() => play(r, c)}><Play size={12} /></button>
                  <code title={c}>{c.split("/").slice(-2).join("/")}</code>
                  {st === false && <span className="tag warn">replaced</span>}
                  {st === true && <span className="tag muted-tag">muted</span>}
                  <button disabled={busy} onClick={() => replaceClips(takesOf(r, [c]))}>Replace…</button>
                  {st !== true && <button disabled={busy} onClick={() => muteClips(takesOf(r, [c]), true)}>Mute</button>}
                  {st !== undefined && <button onClick={() => revertClips([c])}>Undo</button>}
                  <button onClick={() => saveClip(c)}>Save mp3</button>
                </div>
              );
            })}
            {!r.clips.length && <div className="muted">no clips</div>}
          </div>
        )}
      </div>
    );
  };

  const replacedN = [...edited.values()].filter((m) => !m).length;
  const mutedN = edited.size - replacedN;
  const moreCount =
    (filter.edited ? 1 : 0) +
    (filter.perspective ? 1 : 0) +
    (filter.origin ? 1 : 0) +
    (filter.min_duration != null || filter.max_duration != null ? 1 : 0) +
    (filter.only_with_clips ? 0 : 1);
  const moreOpen = moreCount > 0 || undefined;
  const filtersOn = JSON.stringify(filter) !== JSON.stringify(EMPTY);
  const emptyList = () => {
    if (answered?.facets !== facets || answered.filter !== filter) return null;
    const why = whyEmpty({ scope: info?.scope ?? null, detected: info?.detected ?? [], total: facets.total, filtered: filtersOn }, label);
    const act = () => {
      if (why.act === "scope") void setScope(info!.detected);
      else if (why.act === "filters") setFilter(EMPTY);
      else set({ only_with_clips: false });
    };
    return (
      <div className="vo-msg">
        <p>{why.text}</p>
        {why.button && <button onClick={act}>{why.button}</button>}
      </div>
    );
  };

  return (
    <div className="vo">
      <aside className="vo-filters">
        <h3 className="sec-title">Find lines</h3>
        <label className="vo-search">
          <Search size={14} />
          <input placeholder="Search… (-word leaves lines out)" value={filter.text} onChange={(e) => set({ text: e.target.value })} />
          {filter.text && (
            <button className="ghost" aria-label="Clear" onClick={() => set({ text: "" })}>
              <X size={13} />
            </button>
          )}
        </label>
        {info?.scope && (
          <div className="vo-scope">
            <label className="small">Voicelines for (from your mod)</label>
            <div className="vo-chips">
              {info.scope.map((h) => (
                <button key={h} className="on" title="Remove" onClick={() => setScope(info.scope!.filter((x) => x !== h))}>
                  <HeroFace hero={h} size={18} /> {heroLabel(h, heroNames)} <X size={11} />
                </button>
              ))}
              {info.scope.length === 0 && (
                <span className="muted small">{info.detected.length ? "No hero is picked." : "Your mod has no voicelines yet."} Pick whose lines to change:</span>
              )}
            </div>
            <select
              value=""
              onChange={(e) => {
                const h = e.target.value;
                if (!h) return;
                void setScope([...info.scope!, h]);
                if (info.all_heroes.some((x) => x.id === h)) rememberHero(h, heroNames);
              }}
            >
              <option value="">+ add a hero…</option>
              {[
                ["Heroes", info.all_heroes] as const,
                ["Other voices", info.others] as const,
              ].map(([title, list]) => (
                <optgroup key={title} label={title}>
                  {list
                    .filter((h) => !info.scope!.includes(h.id))
                    .map((h) => (
                      <option key={h.id} value={h.id}>
                        {heroLabel(h.id, heroNames)} ({h.count})
                      </option>
                    ))}
                </optgroup>
              ))}
            </select>
          </div>
        )}
        {facets.heroes.length > 1 && <>
        <label className="small">Hero {filter.hero && <b>{heroLabel(filter.hero, heroNames)}</b>}</label>
        <div className="vo-heroes">
          <button className={"vo-face all" + (filter.hero ? "" : " on")} onClick={() => set({ hero: null, topic: null })} title="All heroes">
            All
          </button>
          {facets.heroes
            .filter((h) => !otherIds.has(h.id))
            .sort((x, y) => heroLabel(x.id, heroNames).localeCompare(heroLabel(y.id, heroNames)))
            .map((h) => (
              <button key={h.id} className={"vo-face" + (filter.hero === h.id ? " on" : "")} onClick={() => set({ hero: filter.hero === h.id ? null : h.id, topic: null })} title={`${heroLabel(h.id, heroNames)}: ${grouped(h.count)} lines`}>
                <HeroFace hero={h.id} size={34} />
              </button>
            ))}
        </div>
        {facets.heroes.some((h) => otherIds.has(h.id)) && (
          <select value={filter.hero && otherIds.has(filter.hero) ? filter.hero : ""} onChange={(e) => set({ hero: e.target.value || null, topic: null })}>
            <option value="">Other voices…</option>
            {facets.heroes
              .filter((h) => otherIds.has(h.id))
              .map((h) => (
                <option key={h.id} value={h.id}>
                  {heroLabel(h.id, heroNames)} ({h.count})
                </option>
              ))}
          </select>
        )}
        </>}
        <label className="small">What</label>
        <div className="vo-chips">
          <button className={filter.group == null ? "on" : ""} onClick={() => set({ group: null, sub: null, topic: null })}>
            all
          </button>
          {facets.groups.map((f) => (
            <button
              key={f.id}
              className={filter.group === f.id ? "on" : ""}
              onClick={() => set({ group: filter.group === f.id ? null : f.id, sub: null, topic: null })}
            >
              {groupName(f.id)} <span className="muted">{f.count}</span>
            </button>
          ))}
        </div>
        {filter.group === "ping" && (
          <>
            <label className="small">Ping type</label>
            <div className="vo-chips">
              <button className={filter.sub == null ? "on" : ""} onClick={() => set({ sub: null })}>
                all
              </button>
              {PING_SUBS.map(([id, name]) => (
                <button key={id} className={filter.sub === id ? "on" : ""} onClick={() => set({ sub: filter.sub === id ? null : id })}>
                  {name}
                </button>
              ))}
            </div>
          </>
        )}
        <details className="more-filters" open={moreOpen}>
          <summary>
            More filters{moreCount ? <span className="count-pill">{moreCount} on</span> : null}
          </summary>
        <label className="small">About</label>
        {chips(facets.perspectives, "perspective")}
        <label className="small">Your edits</label>
        <div className="vo-chips">
          {([
            [null, "all lines"],
            ["any", "edited"],
            ["replaced", "replaced"],
            ["muted", "muted"],
          ] as [string | null, string][]).map(([id, name]) => (
            <button key={name} className={filter.edited === id ? "on" : ""} onClick={() => set({ edited: id })}>
              {name}
            </button>
          ))}
        </div>
        {facets.origins.length > 1 && (
          <>
            <label className="small">From (mod / game VPK)</label>
            {chips(facets.origins, "origin")}
          </>
        )}
        <label className="small">Length (seconds)</label>
        <div className="vo-range">
          <input
            placeholder="min"
            value={filter.min_duration ?? ""}
            onChange={(e) => set({ min_duration: num(e.target.value) })}
          />
          <span className="muted">to</span>
          <input
            placeholder={`max ${facets.max_duration.toFixed(0)}`}
            value={filter.max_duration ?? ""}
            onChange={(e) => set({ max_duration: num(e.target.value) })}
          />
        </div>
        <label className="small vo-check">
          <input
            type="checkbox"
            checked={filter.only_with_clips}
            onChange={(e) => set({ only_with_clips: e.target.checked })}
          />{" "}
          only events with audio
        </label>
        </details>
        {filtersOn && (
          <button className="ghost small-btn" onClick={() => setFilter(EMPTY)}>
            Clear all filters
          </button>
        )}
      </aside>

      <section className="vo-main">
        <div className="vo-count small muted">
          <span className="seg">
            <button className={view === "list" ? "on" : ""} onClick={() => setView("list")} title="Every line, one per row">List</button>
            <button className={view === "tree" ? "on" : ""} onClick={() => setView("tree")} title="Grouped by what they are about; whole groups can be replaced or muted">Groups</button>
          </span>
          <span title={`${grouped(facets.total)} voice events${info?.scope ? " for the chosen heroes" : " in this VPK"}. “What” is guessed from the event name.`}>
            {grouped(matches)} of {grouped(facets.total)} lines
          </span>
          {filter.topic && (
            <button className="vo-topic-chip" onClick={() => set({ topic: null })} title="Show other lines again">
              {filter.topic} <X size={11} />
            </button>
          )}
          {view === "list" && rows.length < matches && ` · showing ${grouped(rows.length)}`}
          <span className="vo-hint">{dragging ? "Drop on a line to replace it" : "Space plays, R replaces, M mutes"}</span>
        </div>
        <div className={"vo-list" + (dragging ? " dragging" : "")} ref={listRef} tabIndex={0} onKeyDown={onKeys}>
          {view === "list" && (
            <>
              {rows.map((r) => renderRow(r, ""))}
              {rows.length < matches && (
                <button className="vo-more" onClick={more}>
                  Show more ({grouped(matches - rows.length)} left)
                </button>
              )}
              {!rows.length && emptyList()}
            </>
          )}
          {view === "tree" &&
            (tree == null ? (
              <p className="muted vo-msg">Building the tree…</p>
            ) : tree.length === 0 ? (
              emptyList()
            ) : (
              tree.map((g) => {
                const gp = { group: g.id };
                const gOpen = openGroups.has(branchKey(gp));
                const hasSubs = g.subs.some((x) => x.id !== "");
                const kinds = g.subs.reduce((n, x) => n + x.topics.length, 0);
                return (
                  <div key={branchKey(gp)} className="vo-branch">
                    {branchHead(gp, groupName(g.id), `${grouped(g.count)} line${g.count === 1 ? "" : "s"} · ${kinds} kind${kinds === 1 ? "" : "s"}`, "vo-group")}
                    {gOpen &&
                      g.subs.map((sb) => {
                        const sp = { ...gp, sub: sb.id };
                        const sOpen = !hasSubs || openGroups.has(branchKey(sp));
                        return (
                          <div key={branchKey(sp)} className={hasSubs ? "vo-branch vo-sub" : ""}>
                            {hasSubs && branchHead(sp, subName(sb.id), `${grouped(sb.count)} lines`, "vo-subhead")}
                            {sOpen &&
                              sb.topics.map((t) => {
                                const tp = { ...sp, topic: t.id };
                                const tk = branchKey(tp);
                                const page = topicRows.get(tk);
                                return (
                                  <div key={tk} className="vo-branch vo-topic">
                                    {branchHead(tp, t.id, `${grouped(t.count)} line${t.count === 1 ? "" : "s"}`, "", true)}
                                    {openGroups.has(tk) && (
                                      <div className="vo-topic-rows">
                                        {!page && <p className="muted small vo-msg">Reading these lines…</p>}
                                        {page?.rows.map((r) => renderRow(r, tk))}
                                        {page && page.matches > page.rows.length && (
                                          <p className="muted small vo-msg">
                                            Showing the first {grouped(page.rows.length)} of {grouped(page.matches)}. Pick a hero
                                            to narrow it down.
                                          </p>
                                        )}
                                      </div>
                                    )}
                                  </div>
                                );
                              })}
                          </div>
                        );
                      })}
                  </div>
                );
              })
            ))}
        </div>

        <div className="vo-bar">
          <button onClick={() => skip(-1)} disabled={!now} title="Line before">
            <SkipBack size={15} />
          </button>
          <button className="vo-big" onClick={toggle} disabled={!now} title={time.playing ? "Pause" : "Play"}>
            {time.playing ? <Pause size={17} /> : <Play size={17} />}
          </button>
          <button onClick={() => skip(1)} disabled={!now} title="Next line">
            <SkipForward size={15} />
          </button>
          {now ? <HeroFace hero={now.line.hero} size={32} /> : <span className="hero-face vo-idle"><AudioLines size={16} /></span>}
          <span className="vo-now">
            <b>{now ? now.line.label : "Nothing playing"}</b>
            <span className="muted small">{now ? (now.line.hero ? heroLabel(now.line.hero, heroNames) : "Everyone") : "Press play on a line"}</span>
          </span>
          <input
            className="vo-scrub"
            type="range"
            min={0}
            max={time.d || 1}
            step={0.01}
            value={Math.min(time.t, time.d || 1)}
            disabled={!time.d}
            onChange={(e) => {
              if (audio.current) audio.current.currentTime = parseFloat(e.target.value);
            }}
          />
          <span className="small vo-time">
            {time.t.toFixed(1)} / {time.d.toFixed(1)}s
          </span>
          <button className={autoNext ? "on" : ""} onClick={() => setAutoNext(!autoNext)} title="Keep playing, one line after another">
            <Repeat size={15} />
          </button>
          <span className="vo-level">
            <Volume2 size={15} className="muted" />
            <input className="vo-vol" type="range" min={0} max={1} step={0.02} value={volume} title="Volume" onChange={(e) => setVolume(+e.target.value)} />
          </span>
        </div>
        {playError && <p className="vfx-err small vo-err">Cannot play {playError}</p>}
      </section>
      <aside className="vo-filters vo-right">
      <SoundLibrary onNote={(ok, text) => setNote({ ok, text })} />
      <div className="vo-pack">
          <h3 className="sec-title">Your changes</h3>
          <div className="vo-stats">
            <button className={filter.edited === "replaced" ? "on" : ""} onClick={() => set({ edited: filter.edited === "replaced" ? null : "replaced" })} title="Show the replaced lines">
              <Upload size={14} /> <b>{replacedN}</b> replaced
            </button>
            <button className={filter.edited === "muted" ? "on" : ""} onClick={() => set({ edited: filter.edited === "muted" ? null : "muted" })} title="Show the muted lines">
              <VolumeX size={14} /> <b>{mutedN}</b> muted
            </button>
          </div>
          <label className="small">
            <input type="checkbox" checked={onlyEdits} onChange={(e) => setOnlyEdits(e.target.checked)} /> only my voice edits
          </label>
          <button disabled={busy || (onlyEdits && edited.size === 0)} onClick={packVpk} title="Save a VPK file anywhere, to share or install by hand">
            <FolderInput size={14} /> Save as VPK file…
          </button>
          {note && <p className={"small " + (note.ok ? "" : "vfx-err")}>{note.text}</p>}
        </div>
        <GameTest refresh={edited.size} />
        </aside>
    </div>
  );
}
