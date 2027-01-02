import { copyText } from "../lib/copyText";
import { latest as newestOf } from "../lib/latest";
import { AUDIO_FILTERS } from "../lib/audioFiles";
import SoundLibrary, { SOUND_MIME } from "../components/SoundLibrary";
import SoundEditor from "../components/SoundEditor";
import VoiceRow, { DROP_ATTR, lineKey, type RowActs } from "../components/VoiceRow";
import VoicePlayer from "../components/VoicePlayer";
import HeroPick from "../components/HeroPick";
import FindBox from "../components/FindBox";
import NumberInput from "../components/NumberInput";
import Popover from "../components/Popover";
import { openMenu, type MenuItem } from "../components/ContextMenu";
import { ChevronDown, ChevronRight, Copy, Download, MousePointerClick, Pencil, Play, RotateCcw, Scissors, Search, SlidersHorizontal, Trash2, Upload, Volume2, X } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { invokeGroup, useExternalEdits } from "../lib/edits";
import { editCall } from "../lib/editCall";
import { wasCancelled } from "../lib/jobs";
import { toast } from "../lib/toast";
import { useSaidHere } from "../lib/saidHere";
import { usePlayer, type Track } from "../lib/player";
import { NOTHING, howOf, pick, step, tick, type Picks } from "../lib/pick";
import { change, decode, toWav, type Change } from "../lib/sound";
import { alsoWords, groupWords, manyAlso, replacePlan, rowAlso, rowTakes, takes, takesOf, type Branch } from "../lib/voiceAsk";
import { byName } from "../lib/voiceNames";
import type { LineTakes } from "../lib/commands.gen";
import { whyEmpty } from "../lib/voiceEmpty";
import { heroLabel, heroWords, rememberedHero, rememberHero, spellingsOf, useHeroNames } from "../lib/heroes";
import { confirm, open as openDialog, save as saveDialog } from "@tauri-apps/plugin-dialog";
import type { Facet, VoiceFacets, VoiceFilter, VoiceInfo, VoiceLine, VoicePage, VoiceTreeGroup } from "../types";
import { grouped } from "../lib/numbers";
import "./voicelines.css";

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

/** A branch of the groups as a drop target: JSON of { patch: filter fields, name }. */
const BRANCH_ATTR = "data-drop-branch";
/** Said instead of an error; it also keeps the page from reading again by itself. */
const READ_CANCELLED = "Reading the voicelines was cancelled.";
const PLAY_ON_CLICK = "df.voice.click";
const fileName = (p: string) => p.split(/[\\/]/).pop() ?? p;
const lines = (n: number) => `${grouped(n)} line${n === 1 ? "" : "s"}`;
/** What each take of a line is now, one letter for each: see VoiceRow. */
const marksOf = (r: VoiceLine, edited: Map<string, boolean>) => r.clips.map((c) => (edited.has(c) ? (edited.get(c) ? "d" : "r") : "-")).join("");

/** Every line that passes `filter`; the backend gives at most 1000 at a time. */
async function readAll(filter: VoiceFilter): Promise<VoiceLine[]> {
  const all: VoiceLine[] = [];
  for (;;) {
    const p = await editCall("voice_search", { filter, offset: all.length, limit: 1000 });
    all.push(...p.rows);
    if (!p.rows.length || all.length >= p.matches) return all;
  }
}

export default function Voicelines({ active, epoch }: { active: boolean; epoch: number }) {
  const [facets, setFacets] = useState<VoiceFacets | null>(null);
  const [info, setInfo] = useState<VoiceInfo | null>(null);
  const [loadError, setLoadError] = useState("");
  const [loading, setLoading] = useState(false);

  const [asked, setFilter] = useState<VoiceFilter>(EMPTY);
  const heroNames = useHeroNames();
  // The page shows heroes by their names now, the files have their code names.
  const filter = useMemo(() => {
    const spellings = spellingsOf(asked.text, heroNames);
    return spellings ? { ...asked, spellings } : asked;
  }, [asked, heroNames]);
  const [rows, setRows] = useState<VoiceLine[]>([]);
  const [matches, setMatches] = useState(0);
  // What the rows answer: an empty list says why only once it is the answer to the filter now.
  const [answered, setAnswered] = useState<{ facets: VoiceFacets; filter: VoiceFilter } | null>(null);
  const [openRow, setOpenRow] = useState<string | null>(null);

  // Clips the user edited (kept in memory until packed): clip -> true if deleted (silent), false if replaced.
  const [edited, setEdited] = useState<Map<string, boolean>>(new Map());
  const [note, setNote] = useState<{ ok: boolean; text: string } | null>(null);
  const [busy, setBusy] = useState(false);
  // What went well is said for a while, what went wrong until it is closed.
  useEffect(() => {
    if (!note?.ok || !active) return;
    const h = setTimeout(() => setNote((n) => (n === note ? null : n)), 9000);
    return () => clearTimeout(h);
  }, [note, active]);
  const said = useSaidHere(active);

  // The picked lines, and every line that was on screen, by key.
  const [picks, setPicks] = useState<Picks>(NOTHING);
  // Every line that passes the filter is picked, also those not loaded yet.
  const [every, setEvery] = useState(false);
  const seen = useRef(new Map<string, VoiceLine>());
  const [cursor, setCursor] = useState<string | null>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const [cutting, setCutting] = useState<{ title: string; load: () => Promise<ArrayBuffer>; line?: LineTakes } | null>(null);
  const [soundsAt, setSoundsAt] = useState(0); // counts up when "Your sounds" has to be read again
  const [gain, setGain] = useState(3);
  const stopWork = useRef(false);

  const player = usePlayer((t) => editCall("voice_audio", { clip: t.clip }));
  const [playOnClick, setPlayOnClick] = useState(() => localStorage.getItem(PLAY_ON_CLICK) !== "no");
  useEffect(() => {
    localStorage.setItem(PLAY_ON_CLICK, playOnClick ? "yes" : "no");
  }, [playOnClick]);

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
    player.clearError();
    void refreshEdits().catch(() => {});
  });

  // List or groups. In the groups: which are open, and the lines loaded for each topic.
  const [view, setView] = useState<"list" | "tree">("list");
  const [tree, setTree] = useState<VoiceTreeGroup[] | null>(null);
  const [openGroups, setOpenGroups] = useState<Set<string>>(new Set());
  const [topicRows, setTopicRows] = useState<Map<string, VoicePage>>(new Map());
  // Drag-and-drop: the line (or take) under the cursor while a file is dragged.
  const [dropOver, setDropOver] = useState<string | null>(null);
  const [dragging, setDragging] = useState(false);
  const editKey = filter.edited ? edited : null;

  /** What the dropped files were called before the backend got a copy of each. */
  const dropped = useRef(new Map<string, string>());
  const soundName = (path: string) => dropped.current.get(path) ?? fileName(path);
  const fail = (e: unknown) => setNote({ ok: false, text: [...dropped.current].reduce((said, [path, name]) => said.replaceAll(fileName(path), name), String(e)) });
  const label = (hero: string) => heroLabel(hero, heroNames);
  const lineName = (r: VoiceLine) => heroWords(r.label || r.event, heroNames);
  const unpick = () => (setPicks(NOTHING), setEvery(false));
  const pickedLines = () => [...picks.set].flatMap((k) => seen.current.get(k) ?? []);

  /** Replace takes with a sound file: one take, a line, or several lines. Asks for the files if none are given. */
  async function replaceLines(targets: LineTakes[], files?: string[], told?: string) {
    const all = [...new Set(targets.flatMap((l) => l.clips))];
    if (!all.length) return;
    let paths = files ?? [];
    if (!paths.length) {
      const p = await openDialog({
        multiple: all.length > 1,
        title: all.length > 1 ? "Pick the new audio. Several files are dealt out in order." : "Pick the new audio (MP3, WAV, OGG, FLAC or M4A)",
        filters: AUDIO_FILTERS,
      });
      paths = Array.isArray(p) ? p : typeof p === "string" ? [p] : [];
      if (!paths.length) return;
    }
    // A line of several takes and several files: shuffled, as the game shuffles the takes.
    if (targets.length === 1 && paths.length > 1 && all.length > 1) return spread({ line: targets[0] }, paths, takes(all.length));
    const used = paths.slice(0, all.length);
    setBusy(true);
    setNote(null);
    try {
      const also = await manyAlso(countLine, targets, label);
      let long = 0;
      if (used.length === 1) long = (await editCall("voice_replace", { clips: all, audioPath: used[0] })).duration;
      else
        await invokeGroup("replace voicelines", async (call) => {
          for (const [i, audioPath] of used.entries()) await call("voice_replace", { clips: all.filter((_, k) => k % used.length === i), audioPath });
        });
      await refreshEdits();
      const what = targets.length > 1 ? lines(targets.length) : all.length === 1 ? fileName(all[0]) : `${all.length} takes`;
      setNote({ ok: true, text: told ?? `${what} replaced by ${used.length > 1 ? `${used.length} sounds, in order` : `${soundName(used[0])} (${long.toFixed(1)}s)`}.${paths.length > used.length ? " The other files were not needed." : ""}${also}` });
    } catch (e) {
      fail(e);
      await refreshEdits().catch(() => {});
    } finally {
      setBusy(false);
    }
  }

  /** Puts takes back to the original, whether they were replaced or deleted. */
  async function restore(clips: string[]) {
    const changed = clips.filter((c) => edited.has(c));
    if (!changed.length) return;
    setBusy(true);
    try {
      await invokeGroup("restore voicelines", async (call) => {
        for (const clip of changed) await call("voice_revert", { clip });
      });
      setNote({ ok: true, text: `${changed.length === 1 ? fileName(changed[0]) : takes(changed.length)} back to the original.` });
    } catch (e) {
      fail(e);
    } finally {
      // Also after an error: the clips before the failed one are back.
      await refreshEdits().catch(() => {});
      setBusy(false);
    }
  }

  /** Deletes takes: the game has nothing to say there. */
  async function remove(targets: LineTakes[]) {
    const clips = [...new Set(targets.flatMap((l) => l.clips))].filter((c) => edited.get(c) !== true);
    if (!clips.length) return;
    setBusy(true);
    setNote(null);
    try {
      const also = await manyAlso(countLine, targets, label, true);
      const n = await editCall("voice_mute_clips", { clips, mute: true });
      await refreshEdits();
      const what = targets.length > 1 ? lines(targets.length) : takes(n);
      setNote({ ok: true, text: `Deleted ${what}. The game stays silent there until you restore ${n === 1 ? "it" : "them"}.${n ? also : ""}` });
    } catch (e) {
      fail(e);
    } finally {
      setBusy(false);
    }
  }

  const countLine = (line: LineTakes) => editCall("voice_search", { filter: EMPTY, offset: 0, limit: 0, line });
  const countLines = (where: VoiceFilter) => editCall("voice_search", { filter: where, offset: 0, limit: 0 });

  /** Delete every line that passes the filter plus the branch; without a name it is about the selection. */
  async function removeBranch(patch: Partial<VoiceFilter>, name: string) {
    const where = name ? groupWords(filter, { patch, name }, label) : "the selected lines";
    setBusy(true);
    // This is a job, shown in the strip.
    setNote(null);
    try {
      const those = { ...filter, ...patch };
      // Before the change: a filter by edits passes other lines after it.
      const also = alsoWords((await countLines(those)).touched?.also ?? [], label, true);
      const n = await editCall("voice_mute_matching", { filter: those, mute: true });
      await refreshEdits();
      setNote({ ok: true, text: `Deleted ${takes(n)} in ${where}.${n && also ? " " + also : ""}` });
    } catch (e) {
      said.ended("voice_mute", e);
      if (wasCancelled(e)) setNote({ ok: true, text: "Deleting cancelled." });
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

  /** Works through clips one after another, telling how far it is; the Stop button ends it early. */
  async function through(clips: string[], doing: string, each: (clip: string) => Promise<void>): Promise<number> {
    stopWork.current = false;
    let n = 0;
    for (const clip of clips) {
      if (stopWork.current) break;
      setWork(clips.length > 1 ? `${doing} ${n + 1} of ${grouped(clips.length)}…` : `${doing}…`);
      await each(clip);
      n++;
    }
    return n;
  }
  const [work, setWork] = useState("");

  /** Every take as an MP3 in a folder, under its own name, so changed files can be matched by name again. */
  async function saveMany(clips: string[]) {
    if (clips.length === 1) return saveClip(clips[0]);
    const dir = await openDialog({ directory: true, title: `Where to put ${grouped(clips.length)} MP3s` });
    if (typeof dir !== "string") return;
    const used = new Map<string, number>();
    setBusy(true);
    setNote(null);
    try {
      const n = await through(clips, "Saving", async (clip) => {
        const base = fileName(clip).replace(/\.vsnd_c$/, "");
        const k = used.get(base) ?? 0;
        used.set(base, k + 1);
        await editCall("voice_save_clip", { clip, outPath: `${dir}\\${base}${k ? ` (${k + 1})` : ""}.mp3` });
      });
      setNote({ ok: true, text: `Saved ${n} MP3${n === 1 ? "" : "s"} to ${dir}` });
    } catch (e) {
      fail(e);
    } finally {
      setWork("");
      setBusy(false);
    }
  }

  /** Louder, quieter or cut: each take is changed as it sounds now, and all of it is one step to undo. */
  async function changeSound(clips: string[], c: Change, doing: string) {
    setBusy(true);
    setNote(null);
    let n = 0;
    try {
      await invokeGroup("change a voiceline's sound", async (call) => {
        n = await through(clips, doing, async (clip) => {
          const wav = toWav(change(await decode(await call("voice_audio", { clip })), c));
          const audioPath = await call("voice_stage_file", wav, { headers: { "x-ext": "wav" } });
          await call("voice_replace", { clips: [clip], audioPath });
        });
      });
      setNote({ ok: true, text: `${takes(n)} changed.` });
    } catch (e) {
      fail(e);
    } finally {
      setWork("");
      await refreshEdits().catch(() => {});
      setBusy(false);
    }
  }

  /** Sounds named like a take go to that take. */
  async function matchNames(paths: string[]) {
    setBusy(true);
    setNote(null);
    try {
      const { found, left } = byName(paths, await readAll({ ...EMPTY, hero: filter.hero }));
      if (!found.length) return setNote({ ok: false, text: "None of these sounds is named like a voiceline. Save lines as MP3 to get their names." });
      await invokeGroup("replace voicelines", async (call) => {
        for (const { clip, path } of found) await call("voice_replace", { clips: [clip], audioPath: path });
      });
      setNote({ ok: true, text: `${takes(found.length)} replaced by the sound of the same name.${left.length ? ` ${left.length} sound${left.length === 1 ? " has" : "s have"} no line of that name: ${left.slice(0, 3).map(fileName).join(", ")}${left.length > 3 ? "…" : ""}` : ""}` });
    } catch (e) {
      fail(e);
    } finally {
      await refreshEdits().catch(() => {});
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

  const opening = useRef(newestOf()).current;
  const load = useCallback(() => {
    // What is read for a mod that was left since is not shown.
    const still = opening();
    setLoading(true);
    setLoadError("");
    editCall("voice_open")
      .then((i) => {
        const last = i.scope?.length === 0 ? rememberedHero(i.all_heroes.map((h) => h.id), i.detected, heroNames) : null;
        return last && still() ? editCall("voice_set_scope", { heroes: [last] }) : i;
      })
      .then((i) => still() && applyInfo(i))
      .catch((e) => {
        if (!still()) return;
        said.ended("voice_open", e);
        setLoadError(wasCancelled(e) ? READ_CANCELLED : String(e));
      })
      .finally(() => still() && setLoading(false));
  }, [applyInfo]);

  // The opened VPK (or its game layer) changed: drop the old index and rows.
  const seenEpoch = useRef(epoch);
  useEffect(() => {
    if (seenEpoch.current === epoch) return;
    seenEpoch.current = epoch;
    opening();
    setLoading(false);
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
    player.stop();
  }, [epoch]);

  // Other lines are shown: what was picked among the old ones would be changed unseen.
  useEffect(() => {
    unpick();
    setCursor(null);
    seen.current = new Map();
  }, [filter, view, facets]);
  for (const r of rows) seen.current.set(lineKey(r), r);
  for (const p of topicRows.values()) for (const r of p.rows) seen.current.set(lineKey(r), r);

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

  const filterNow = useRef(filter);
  filterNow.current = filter;
  const openNow = useRef(openGroups);
  openNow.current = openGroups;
  /** The lines of a topic that is open, by its key. */
  const readTopic = (key: string) =>
    editCall("voice_search", { filter: { ...filter, ...JSON.parse(key) }, offset: 0, limit: 1000 })
      .then((p) => filterNow.current === filter && setTopicRows((m) => new Map(m).set(key, p)))
      .catch((e) => filterNow.current === filter && setLoadError(String(e)));

  // With the "your edits" filter on, lists follow edits as they happen.
  // Tree view: group/topic counts for the current filter. The lines of open topics are read anew for it.
  useEffect(() => {
    setTopicRows(new Map());
    if (!facets || view !== "tree") return;
    let live = true;
    const h = setTimeout(() => {
      editCall("voice_tree", { filter })
        .then((t) => {
          if (!live) return;
          setTree(t);
          const there = new Set(t.flatMap((g) => g.subs.flatMap((s) => s.topics.map((x) => branchKey({ group: g.id, sub: s.id, topic: x.id })))));
          for (const key of openNow.current) if (there.has(key)) void readTopic(key);
        })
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
    if (load && !topicRows.has(key)) void readTopic(key);
  };

  // Drop an audio file on a line (all its takes), on one take, or on several picked lines.
  const activeRef = useRef(active);
  activeRef.current = active;
  /** Files dropped on a target (see targetOf below). */
  async function onDrop(target: string, paths: string[]) {
    if (target.startsWith("c:")) {
      const line = JSON.parse(target.slice(2)) as LineTakes;
      const key = lineKey(line);
      const whole = seen.current.get(key)?.clips.length === line.clips.length;
      if (whole && picks.set.has(key) && picks.set.size > 1) return replaceLines(pickedLines().map(rowTakes), paths);
      return replaceLines([line], paths);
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
            ? `Replaced ${takes(r.clips)} in ${name} with ${soundName(paths[0])}.${also}`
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
      setNote({ ok: true, text: `${name ? groupWords(filter, { patch, name }, label) + ": " : ""}${takes(n)} back to the original.` });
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
        if (!t) return setNote({ ok: false, text: "Drop it onto a voiceline, one of its takes, or a group." });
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
        setNote({ ok: false, text: "Drop files onto a voiceline, one of its takes, or a group." });
        return;
      }
      try {
        const paths: string[] = [];
        for (const f of files) {
          const ext = (/\.([a-z0-9]{1,5})$/i.exec(f.name)?.[1] ?? "bin").toLowerCase();
          const path = await editCall("voice_stage_file", await f.arrayBuffer(), { headers: { "x-ext": ext } });
          dropped.current.set(path, f.name);
          paths.push(path);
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

  // The next lines come by themselves when the end of the list is near.
  const reading = useRef<VoiceFilter | null>(null);
  const more = () => {
    if (reading.current === filter || rows.length >= matches || answered?.filter !== filter) return;
    reading.current = filter;
    editCall("voice_search", { filter, offset: rows.length, limit: PAGE })
      .then((p) => reading.current === filter && setRows((r) => [...r, ...p.rows]))
      .catch((e) => setLoadError(String(e)))
      .finally(() => reading.current === filter && (reading.current = null));
  };

  const track = (r: VoiceLine, clip = r.clips[0]): Track => ({ id: lineKey(r), clip, title: lineName(r), under: [r.hero ? label(r.hero) : "Everyone", groupName(r.group)].join(" · "), hero: r.hero });
  /** The lines as they stand on screen, in either view. */
  const order = () => [...(listRef.current?.querySelectorAll<HTMLElement>("[data-line]") ?? [])].map((x) => x.dataset.line!);
  const inOrder = () => order().flatMap((k) => seen.current.get(k) ?? []);

  function playLine(r: VoiceLine, clip?: string) {
    const key = lineKey(r);
    const it = clip ?? r.clips[0];
    if (!it) return;
    if (player.now?.id === key && (!clip || player.now.clip === clip) && player.playing) return player.toggle();
    const all = inOrder().filter((x) => x.clips.length);
    const at = all.findIndex((x) => lineKey(x) === key);
    player.play(at < 0 ? [track(r, it)] : all.map((x, i) => track(x, i === at ? it : x.clips[0])), Math.max(0, at));
  }
  const choose = (p: Picks, key: string | null) => {
    setPicks(p);
    setEvery(false);
    setCursor(key);
  };
  async function pickAll() {
    if (picks.set.size && (every || picks.set.size >= matches)) return unpick();
    try {
      const all = rows.length < matches || view === "tree" ? await readAll(filter) : rows;
      for (const r of all) seen.current.set(lineKey(r), r);
      setPicks({ set: new Set(all.map(lineKey)), at: null });
      setEvery(true);
    } catch (e) {
      fail(e);
    }
  }

  const picked = picks.set.size;
  const chosen = useMemo(() => pickedLines(), [picks]);
  const chosenClips = useMemo(() => [...new Set(chosen.flatMap((r) => r.clips))], [chosen]);
  const anyChanged = chosenClips.some((c) => edited.has(c));
  const anyThere = chosenClips.some((c) => edited.get(c) !== true);
  const doReplace = () => void replaceLines(chosen.map(rowTakes));
  // With every line picked the filter says it in fewer words, and it runs as a job that can be cancelled.
  const doRemove = () => void (every && picked > PAGE ? removeBranch({}, "") : remove(chosen.map(rowTakes)));
  const doRestore = () => void (every && picked > PAGE ? resetBranch({}, "") : restore(chosenClips));
  const doPlay = () => player.play(chosen.flatMap((r) => r.clips.map((c) => track(r, c))), 0, true);

  /** Arrows walk the list, Shift takes the lines along, Space plays, Enter shows the takes, Delete deletes, R replaces. */
  const onKeys = (e: React.KeyboardEvent) => {
    if (/^(INPUT|SELECT|TEXTAREA)$/.test((e.target as HTMLElement).tagName) && (e.target as HTMLInputElement).type !== "checkbox") return;
    const k = e.key.toLowerCase();
    if ((e.ctrlKey || e.metaKey) && k === "a") {
      e.preventDefault();
      if (!every) void pickAll();
      return;
    }
    if (e.ctrlKey || e.metaKey || e.altKey) return;
    // Buttons keep their own Enter and Space.
    if ((e.target as HTMLElement).tagName === "BUTTON" && (k === " " || k === "enter")) return;
    const r = cursor ? seen.current.get(cursor) : undefined;
    if (k === "arrowdown" || k === "arrowup") {
      const next = step(order(), cursor, k === "arrowdown" ? 1 : -1);
      if (!next) return;
      choose(pick(picks, order(), next, { shift: e.shiftKey }), next);
      listRef.current?.querySelector(`[data-line="${CSS.escape(next)}"]`)?.scrollIntoView({ block: "nearest" });
    } else if (k === " ") {
      if (r && player.now?.id !== cursor) playLine(r);
      else player.toggle();
    } else if (k === "escape" && picked) unpick();
    else if (k === "enter" && r) setOpenRow((o) => (o === cursor ? null : cursor));
    else if (k === "delete" && picked && !busy) doRemove();
    else if (k === "r" && picked && !busy) doReplace();
    else return;
    e.preventDefault();
  };

  const cutTake = (r: VoiceLine, clip: string) => setCutting({ title: lineName(r), load: () => editCall("voice_audio", { clip }), line: takesOf(r, [clip]) });
  const rowMenu = (e: React.MouseEvent, r: VoiceLine) => {
    const key = lineKey(r);
    // A right click on a picked line is about all picked ones, on another line about that one.
    const many = picks.set.has(key) && picks.set.size > 1;
    if (!picks.set.has(key)) choose({ set: new Set([key]), at: key }, key);
    const these = many ? pickedLines() : [r];
    const targets = these.map(rowTakes);
    const clips = [...new Set(these.flatMap((x) => x.clips))];
    const n = clips.length;
    const items: MenuItem[] = [
      { title: many ? lines(these.length) : lineName(r) },
      { label: "Play", icon: Play, keys: "Space", off: !n, run: () => (many ? player.play(these.flatMap((x) => x.clips.map((c) => track(x, c))), 0, true) : playLine(r)) },
      { label: "Replace…", icon: Upload, keys: "R", off: !n || busy, run: () => void replaceLines(targets) },
      ...(many ? [] : ([{ label: "Cut or change volume…", icon: Scissors, off: !n || busy, run: () => (r.clips.length > 1 ? (setOpenRow(key), toast("Choose the take to edit")) : cutTake(r, r.clips[0])) }] as MenuItem[])),
      { label: n > 1 ? `Save ${n} MP3s…` : "Save as MP3…", icon: Download, off: !n || busy, run: () => void saveMany(clips) },
      "line",
      { label: "Restore the original", icon: RotateCcw, off: busy || !clips.some((c) => edited.has(c)), run: () => void restore(clips) },
      { label: "Delete", icon: Trash2, keys: "Del", danger: true, off: busy || !clips.some((c) => edited.get(c) !== true), run: () => void remove(targets) },
      ...(many
        ? []
        : (["line", { label: "Show lines like it", icon: Search, run: () => set({ text: "", hero: r.hero, group: r.group, sub: r.sub || null, topic: r.topic }) }, { label: "Copy event name", icon: Copy, run: () => void copyText(r.event) }] as MenuItem[])),
    ];
    openMenu(e, items);
  };
  const latest = useRef<RowActs>(null!);
  latest.current = {
    click: (e, r) => {
      const how = howOf(e);
      const key = lineKey(r);
      choose(pick(picks, order(), key, how), key);
      if (playOnClick && !how.ctrl && !how.shift && e.detail === 1 && r.clips.length) playLine(r);
    },
    tick: (e, r) => choose(tick(picks, order(), lineKey(r), howOf(e)), lineKey(r)),
    play: (r, clip) => playLine(r, clip),
    open: (r) => setOpenRow((o) => (o === lineKey(r) ? null : lineKey(r))),
    menu: rowMenu,
    replace: (r, clip) => void replaceLines([takesOf(r, [clip])]),
    remove: (r, clip) => void remove([takesOf(r, [clip])]),
    restore: (_, clip) => void restore([clip]),
    cut: cutTake,
    save: (clip) => void saveClip(clip),
  };
  const rowActs = useMemo<RowActs>(() => Object.fromEntries((["click", "tick", "play", "open", "menu", "replace", "remove", "restore", "cut", "save"] as const).map((k) => [k, (...a: unknown[]) => (latest.current[k] as (...x: unknown[]) => void)(...a)])) as RowActs, []);

  const set = (patch: Partial<VoiceFilter>) => setFilter((f) => ({ ...f, ...patch }));
  const num = (s: string) => (s.trim() === "" || isNaN(Number(s)) ? null : Number(s));

  if (loadError && !facets) {
    const stopped = loadError === READ_CANCELLED;
    return (
      <div className="vl-msg">
        <p className={stopped ? "muted" : "vfx-err"}>{loadError}</p>
        {!stopped && !loadError.includes("VPK Browser") && <p className="muted small">Open a VPK in the VPK Browser first (and a game VPK under it if it is a mod), then try again.</p>}
        <button onClick={load}>Try again</button>
      </div>
    );
  }
  if (!facets) return <p className="muted vl-msg">{loading ? "Reading voice files… (a few seconds)" : "…"}</p>;
  const otherIds = new Set(info?.others.map((h) => h.id));

  const chips = (list: [string | null, string, number?][], on: string | null, pickOne: (id: string | null) => void) => (
    <div className="chips">
      {list.map(([id, name, n]) => (
        <button key={name} className={"chip" + (on === id ? " on" : "")} aria-pressed={on === id} onClick={() => pickOne(on === id ? null : id)}>
          {name} {n != null && <span className="muted">{grouped(n)}</span>}
        </button>
      ))}
    </div>
  );
  const facetChips = (list: Facet[], name: (id: string) => string = (x) => x) => [[null, "Any"], ...list.map((f) => [f.id, name(f.id), f.count])] as [string | null, string, number?][];

  /** Header of a group: open or close it, how much is in it, a menu for all of it, and a drop target for files. */
  const branchHead = (patch: Partial<VoiceFilter>, name: string, about: string, cls: string, loadsRows = false) => {
    const key = branchKey(patch);
    const open = openGroups.has(key);
    const drop: Branch = { patch, name };
    const dropJson = JSON.stringify(drop);
    const flip = () => toggleBranch(key, loadsRows ? patch : undefined);
    const menu = (e: React.MouseEvent) =>
      openMenu(e, [
        { title: `Every line in "${name}"` },
        { label: "Replace…", icon: Upload, off: busy, run: () => void pickForBranch(drop) },
        { label: "Restore the originals", icon: RotateCcw, off: busy, run: () => void resetBranch(patch, name) },
        { label: "Delete", icon: Trash2, danger: true, off: busy, run: () => void removeBranch(patch, name) },
      ]);
    return (
      <div className={"vl-group " + cls + (dropOver === "b:" + dropJson ? " drop" : "")} {...{ [BRANCH_ATTR]: dropJson }} onContextMenu={menu} title="Drop audio files here to replace every line in this group">
        <button className="vl-fold" onClick={flip} aria-expanded={open}>
          {open ? <ChevronDown size={15} /> : <ChevronRight size={15} />} <b>{name}</b> <span className="muted">{about}</span>
        </button>
        <button className="ghost small-btn" onClick={menu}>
          Change all <ChevronDown size={13} />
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

  const several = (info?.scope ?? facets.heroes).length !== 1 && !filter.hero;
  const renderRow = (r: VoiceLine) => {
    const key = lineKey(r);
    const here = player.now?.id === key;
    return (
      <VoiceRow
        key={key}
        r={r}
        name={lineName(r)}
        acts={rowActs}
        marks={marksOf(r, edited)}
        kind={filter.group ? r.perspective : `${groupName(r.group)} · ${r.perspective}`}
        who={several ? (r.hero ? label(r.hero) : "Everyone") : null}
        mine={facets.origins.length > 1 && r.origin === "mod"}
        picked={picks.set.has(key)}
        at={cursor === key}
        open={openRow === key}
        clip={here ? player.now!.clip : null}
        playing={here && player.playing}
        over={dropOver && dropOver.startsWith("c:") && JSON.parse(dropOver.slice(2)).event === r.event ? dropOver : null}
        busy={busy}
      />
    );
  };

  const changedN = edited.size;
  const moreCount = [filter.perspective, filter.origin, filter.edited && filter.edited !== "any", filter.min_duration != null || filter.max_duration != null, !filter.only_with_clips].filter(Boolean).length;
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
      <div className="vl-msg">
        <p>{why.text}</p>
        {why.button && <button onClick={act}>{why.button}</button>}
      </div>
    );
  };

  const heroId = filter.hero ?? (info?.scope?.length === 1 ? info.scope[0] : null);
  // A mod shows the lines of the heroes it is for; the game's own file holds everyone.
  const pickHero = (h: string | null) => {
    if (!info?.scope) return set({ hero: h, topic: null });
    void setScope(h ? [h] : info.detected);
    if (h && info.all_heroes.some((x) => x.id === h)) rememberHero(h, heroNames);
  };
  const about = (h: Facet) => ({ id: h.id, note: lines(h.count) });

  return (
    <div className="vl">
      <section className="vl-main">
        <div className="vl-top">
          <HeroPick
            heroes={(info?.scope ? info.all_heroes : facets.heroes.filter((h) => !otherIds.has(h.id))).map(about)}
            others={(info?.scope ? info.others : facets.heroes.filter((h) => otherIds.has(h.id))).map(about)}
            value={heroId}
            all={!info?.scope ? "All heroes" : info.detected.length > 1 ? "All heroes of your mod" : undefined}
            onPick={pickHero}
          />
          <FindBox value={filter.text} onChange={(text) => set({ text })} label="Search the voicelines" placeholder="Search lines" title="A word with a minus in front leaves lines out: ult -ally" shortcut />
          <Popover label={<><SlidersHorizontal size={15} /> Filters</>} count={moreCount} panel="vl-filters" bare>
            <h4 className="pop-h">Who it is about</h4>
            {chips(facetChips(facets.perspectives), filter.perspective, (perspective) => set({ perspective }))}
            {facets.origins.length > 1 && (
              <>
                <h4 className="pop-h">Where it comes from</h4>
                {chips(facetChips(facets.origins, (x) => (x === "mod" ? "Your mod" : "The game")), filter.origin, (origin) => set({ origin }))}
              </>
            )}
            <h4 className="pop-h">Your changes</h4>
            {chips([[null, "Any line"], ["any", "Changed"], ["replaced", "Replaced"], ["muted", "Deleted"]], filter.edited, (e) => set({ edited: e }))}
            <h4 className="pop-h">Length in seconds</h4>
            <div className="pop-row">
              <NumberInput aria-label="At least" placeholder="From" value={filter.min_duration ?? ""} onText={(t) => set({ min_duration: num(t) })} />
              <NumberInput aria-label="At most" placeholder={`To ${facets.max_duration.toFixed(0)}`} value={filter.max_duration ?? ""} onText={(t) => set({ max_duration: num(t) })} />
            </div>
            <label className="pop-check">
              <input type="checkbox" checked={!filter.only_with_clips} onChange={(e) => set({ only_with_clips: !e.target.checked })} /> Show events without a sound
            </label>
            {moreCount > 0 && <button onClick={() => set({ perspective: null, origin: null, edited: null, min_duration: null, max_duration: null, only_with_clips: true })}>Reset filters</button>}
          </Popover>
          <span className="seg" role="group" aria-label="View">
            <button className={view === "list" ? "on" : ""} aria-pressed={view === "list"} onClick={() => setView("list")} title="Every line, one per row">List</button>
            <button className={view === "tree" ? "on" : ""} aria-pressed={view === "tree"} onClick={() => setView("tree")} title="By what they are about; whole groups can be changed at once">Groups</button>
          </span>
        </div>
        <div className="vl-kinds">
          {chips([[null, "All"], ...facets.groups.map((f) => [f.id, groupName(f.id), f.count] as [string, string, number])], filter.group, (group) => set({ group, sub: null, topic: null }))}
          {filter.group === "ping" && <div className="vl-subs">{chips([[null, "All pings"], ...PING_SUBS], filter.sub, (sub) => set({ sub }))}</div>}
        </div>

        <div className={"vl-head" + (picked ? " picking" : "")}>
          <input
            type="checkbox"
            aria-label="Select every line"
            title="Select every line (Ctrl+A)"
            checked={picked > 0 && (every || picked >= matches)}
            ref={(el) => {
              if (el) el.indeterminate = picked > 0 && !every && picked < matches;
            }}
            onChange={() => void pickAll()}
          />
          {picked ? (
            <>
              <b>{grouped(picked)} selected</b>
              <span className="vl-acts">
                <button onClick={doPlay} disabled={!chosenClips.length}><Play size={14} /> Play</button>
                <button onClick={doReplace} disabled={busy || !chosenClips.length} title="Replace with your own sounds (R)"><Upload size={14} /> Replace</button>
                <Popover label={<><Volume2 size={15} /> Volume</>} title="Make them louder or quieter" disabled={busy || !anyThere} bare>
                  {(close) => (
                    <>
                      <div className="pop-row">
                        <input type="range" aria-label="Louder or quieter" min={-18} max={18} step={1} value={gain} onChange={(e) => setGain(+e.target.value)} />
                        <span className="vl-db">{gain > 0 ? "+" : ""}{gain} dB</span>
                      </div>
                      <button className="primary" disabled={!gain} onClick={() => (close(), void changeSound(chosenClips.filter((c) => edited.get(c) !== true), { gain }, "Changing"))}>
                        Make {lines(picked)} {gain < 0 ? "quieter" : "louder"}
                      </button>
                    </>
                  )}
                </Popover>
                <button onClick={() => void saveMany(chosenClips)} disabled={busy || !chosenClips.length} title="Save as MP3 files"><Download size={14} /> Save</button>
                <button onClick={doRestore} disabled={busy || !anyChanged} title="Bring the originals back"><RotateCcw size={14} /> Restore</button>
                <button className="danger-btn" onClick={doRemove} disabled={busy || !anyThere} title="The game says nothing there any more (Delete)"><Trash2 size={14} /> Delete</button>
              </span>
              <button className="icon-btn" onClick={unpick} title="Clear the selection (Esc)" aria-label="Clear the selection"><X size={16} /></button>
            </>
          ) : (
            <>
              <span className="muted" title={`${grouped(facets.total)} voice events${info?.scope ? " for the chosen heroes" : " in this VPK"}`}>{lines(matches)}</span>
              {filter.topic && (
                <button className="chip on" onClick={() => set({ topic: null })} title="Show other lines again">
                  {heroWords(filter.topic, heroNames)} <X size={12} />
                </button>
              )}
              <span className="vl-space" />
              {(changedN > 0 || filter.edited) && (
                <button className={"chip" + (filter.edited ? " on" : "")} aria-pressed={!!filter.edited} onClick={() => set({ edited: filter.edited ? null : "any" })} title="Show only the lines you changed">
                  <Pencil size={12} /> Changed {changedN}
                </button>
              )}
            </>
          )}
        </div>

        <div className={"vl-list" + (dragging ? " dragging" : "")} ref={listRef} tabIndex={0} role="listbox" aria-multiselectable aria-label="Voicelines" onKeyDown={onKeys} onScroll={(e) => e.currentTarget.scrollHeight - e.currentTarget.scrollTop - e.currentTarget.clientHeight < 800 && view === "list" && more()}>
          {view === "list" && (
            <>
              {rows.map(renderRow)}
              {rows.length > 0 && rows.length < matches && <button className="ghost vl-rest" onClick={more}>{grouped(matches - rows.length)} more</button>}
              {!rows.length && emptyList()}
            </>
          )}
          {view === "tree" &&
            (tree == null ? (
              <p className="muted vl-msg">Sorting the lines into groups…</p>
            ) : tree.length === 0 ? (
              emptyList()
            ) : (
              tree.map((g) => {
                const gp = { group: g.id };
                const hasSubs = g.subs.some((x) => x.id !== "");
                return (
                  <div key={branchKey(gp)}>
                    {branchHead(gp, groupName(g.id), grouped(g.count), "top")}
                    {openGroups.has(branchKey(gp)) &&
                      g.subs.map((sb) => {
                        const sp = { ...gp, sub: sb.id };
                        const sOpen = !hasSubs || openGroups.has(branchKey(sp));
                        return (
                          <div key={branchKey(sp)} className={hasSubs ? "vl-in" : ""}>
                            {hasSubs && branchHead(sp, subName(sb.id), grouped(sb.count), "")}
                            {sOpen &&
                              sb.topics.map((t) => {
                                const tp = { ...sp, topic: t.id };
                                const tk = branchKey(tp);
                                const page = topicRows.get(tk);
                                return (
                                  <div key={tk} className="vl-in">
                                    {branchHead(tp, heroWords(t.id, heroNames), grouped(t.count), "", true)}
                                    {openGroups.has(tk) && (
                                      <div className="vl-in">
                                        {!page && <p className="muted small vl-msg">Reading these lines…</p>}
                                        {page?.rows.map(renderRow)}
                                        {page && page.matches > page.rows.length && (
                                          <p className="muted small vl-msg">
                                            The first {grouped(page.rows.length)} of {grouped(page.matches)}. Pick a hero to narrow it down.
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

        {(note || work || player.error) && (
          <div className={"vl-note" + (work || (note?.ok && !player.error) ? "" : " bad")} role="status">
            <span>{work || (player.error ? `Cannot play ${player.error}` : note!.text)}</span>
            {work ? (
              <button className="ghost small-btn" onClick={() => (stopWork.current = true)}>Stop</button>
            ) : (
              <button className="icon-btn" aria-label="Hide" title="Hide" onClick={() => (setNote(null), player.clearError())}><X size={14} /></button>
            )}
          </div>
        )}
        <VoicePlayer player={player} />
      </section>
      <aside className="vl-side">
        <SoundLibrary
          key={soundsAt}
          onNote={(ok, text) => setNote({ ok, text })}
          useOn={picked ? lines(picked) : null}
          onUse={(paths) => void replaceLines(chosen.map(rowTakes), paths)}
          onMatch={(paths) => void matchNames(paths)}
          onCut={(title, load) => setCutting({ title, load })}
          busy={busy}
        />
        <label className="pop-check vl-click" title="A click on a line selects it and plays it">
          <input type="checkbox" checked={playOnClick} onChange={(e) => setPlayOnClick(e.target.checked)} /> <MousePointerClick size={14} /> Play a line when I click it
        </label>
      </aside>
      {cutting && (
        <SoundEditor
          title={cutting.title}
          load={cutting.load}
          useLabel="Use on this line"
          use={
            cutting.line &&
            (async (wav) => {
              const audioPath = await editCall("voice_stage_file", wav, { headers: { "x-ext": "wav" } });
              await replaceLines([cutting.line!], [audioPath], `“${cutting.title}” now plays your cut.`);
            })
          }
          keep={async (wav, name) => {
            await editCall("sounds_add", wav, { headers: { "x-name": encodeURIComponent(name.replace(/[\\/:*?"<>|]/g, "") + ".wav"), "x-dir": "" } });
            setSoundsAt((n) => n + 1);
          }}
          onClose={() => setCutting(null)}
        />
      )}
    </div>
  );
}
