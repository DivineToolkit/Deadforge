import { useContext, useEffect, useRef, useState, useSyncExternalStore } from "react";
import { setStartsGame, startsGame, watchStartsGame } from "../lib/startChoice";
import { bringBack, saveEdits, useEditState } from "../lib/edits";
import { editCall } from "../lib/editCall";
import { LINGER, noted, wasCancelled } from "../lib/jobs";
import { useSaidHere } from "../lib/saidHere";
import { OnPage } from "../lib/onPage";
import { save as saveDialog } from "@tauri-apps/plugin-dialog";
import { modTitle, setModTitle, stem } from "../lib/modNames";
import { useModLabels } from "../lib/modLabel";
import { isGamePak } from "../lib/recent";
import { ask } from "../lib/ask";
import { fileCount } from "./fileTypes";
import Safe from "./Safe";
import { packNotes, asideLine, backupChoices, backupsSize, editTotal, forSavesLine, freedText, freeQuestion, installedText, mb, leftText, movedText, packChoice, packLine, putBackMoves, runningText, startText, type AddonsInfo, type Aside, type Choice } from "../lib/pack";

type Kept = ReturnType<typeof backupChoices>[number];
type Props = { refresh?: number; bare?: boolean };

const lower = (yes: boolean, text: string) => (yes ? text[0].toLowerCase() + text.slice(1) : text);

/** The panel fails alone: the page around it goes on. */
export default function GameTest(props: Props) {
  return (
    <Safe panel>
      <Panel {...props} />
    </Safe>
  );
}

/**
 * Pack the opened mod with every edit (voicelines and recolors) straight into the game's
 * addons folder, then start Deadlock. `refresh` changes when edits change.
 */
function Panel({ refresh = 0, bare = false }: Props) {
  const [info, setInfo] = useState<AddonsInfo | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const [choice, setChoice] = useState<Choice | null>(null);
  const name = choice?.name ?? "";
  // Unticked once, the game is not started by surprise later, from this card or another.
  const launch = useSyncExternalStore(watchStartsGame, startsGame);
  // What the mod is called in the Mod Library: asked every time you pack.
  const [typed, setModName] = useState<string | null>(null);
  const vpk = choice?.vpk;
  const named = useRef(vpk);
  useEffect(() => {
    // A name typed for one mod is not the name of the next one.
    const same = named.current === vpk;
    named.current = vpk;
    setModName((cur) => (name && modTitle(name)) || (same ? cur : null));
  }, [vpk, name]);
  // Until then what the app calls it, unless that is only its number.
  const label = useModLabels(vpk && !isGamePak(vpk) ? [vpk] : [])(vpk ?? "");
  const modName = typed ?? (!vpk || isGamePak(vpk) || label.includes(stem(vpk)) ? "" : label);
  const [busy, setBusy] = useState(false);
  // A model swap that leaves voice and UI to the game or to other mods. Off every time: it drops files.
  const [omitMedia, setOmitMedia] = useState(false);
  const [note, setNote] = useState<{ ok: boolean; text: string; brief?: boolean } | null>(null);
  // The panel is on several pages, and only the one that is shown can say what failed.
  const failed = useSaidHere(useContext(OnPage));
  useEffect(() => {
    failed.showing("export", note?.text);
    failed.showing("test", note?.text);
  }, [note]);
  // What a pack did can land below the fold of a side column.
  const said = useRef<HTMLParagraphElement>(null);
  useEffect(() => void said.current?.scrollIntoView({ block: "nearest" }), [note]);
  // A cancel is old news once other work runs.
  useEffect(() => {
    if (!note?.brief) return;
    const t = setTimeout(() => setNote(null), LINGER.cancelled);
    return () => clearTimeout(t);
  }, [note]);
  const es = useEditState(refresh);
  const unsaved = !!es?.dirty;

  const load = () =>
    editCall("game_addons")
      .then((i) => {
        const now = i as AddonsInfo;
        setInfo(now);
        setErr(null);
        setChoice((cur) => packChoice(cur, now));
      })
      .catch((e) => setErr(String(e)));

  useEffect(() => {
    void load();
    window.addEventListener("df-edits", load);
    return () => window.removeEventListener("df-edits", load);
  }, [refresh]);

  // Closed or started since the last look.
  useEffect(() => {
    window.addEventListener("focus", load);
    return () => window.removeEventListener("focus", load);
  }, []);

  /** A .zip for Deadlock Mod Manager ("Add Local Mod"). */
  async function exportDmm() {
    const base = (modName.trim() || "my_mod").replace(/[\\/:*?"<>|]+/g, "_");
    const out = await saveDialog({ title: "Export for Deadlock Mod Manager", defaultPath: `${base}.zip`, filters: [{ name: "Zip", extensions: ["zip"] }] });
    if (!out) return;
    setBusy(true);
    setNote(null);
    try {
      const r = await editCall("export_dmm", { output: out, pakName: name || null, omitBundledMedia: omitMedia });
      if (name) setModTitle(name, modName.trim());
      setNote({
        ok: true,
        text: `Exported ${r.path} (${fileCount(r.files)}, ${r.edited} edited, ${mb(r.bytes)}).${packNotes(r)} In Deadlock Mod Manager: Add Local Mod, drop this zip in, give it a name.`,
      });
    } catch (e) {
      if (wasCancelled(e)) noted("export", "cancelled", e);
      else failed.ended("export", e);
      setNote(wasCancelled(e) ? { ok: true, text: "Export cancelled.", brief: true } : { ok: false, text: String(e) });
    } finally {
      setBusy(false);
    }
  }

  async function go() {
    setBusy(true);
    setNote(null);
    // Nothing goes into the game until the changes are saved: the button says that it does both.
    if (unsaved)
      try {
        await saveEdits();
      } catch (e) {
        setNote({ ok: false, text: String(e) });
        return setBusy(false);
      }
    try {
      const r = await editCall("test_in_game", { name, launch, omitBundledMedia: omitMedia });
      setModTitle(name, modName.trim());
      setNote({ ok: true, text: installedText(r, name) + startText(r, launch) });
      void load();
    } catch (e) {
      if (wasCancelled(e)) noted("test", "cancelled", e);
      else failed.ended("test", e);
      setNote(wasCancelled(e) ? { ok: true, text: "Test in game cancelled.", brief: true } : { ok: false, text: String(e) });
      void load();
    } finally {
      setBusy(false);
    }
  }

  async function putBack(b: Kept) {
    const { pak, name: backup } = b;
    const answer = await ask({
      title: `Put ${backup} back?`,
      text: `This is ${b.what}. It becomes ${pak} again. The backup stays, and the file that is there now is kept too, unless you packed it since you started Deadforge and none of your changes lie on it.${info ? putBackMoves(info, b) : ""}`,
      choices: [
        { id: "yes", label: "Put it back", primary: true },
        { id: "cancel", label: "Cancel" },
      ],
    });
    if (answer !== "yes") return;
    setBusy(true);
    setNote(null);
    try {
      const r = await editCall("backup_restore", { pak, backup });
      setNote({ ok: true, text: `${pak} is ${backup} again.` + (r.kept ? ` The file that was there is kept as ${r.kept}.` : "") + leftText(r) + (r.moved ? movedText(r.ours) : "") });
      void load();
    } catch (e) {
      setNote({ ok: false, text: String(e) });
    } finally {
      setBusy(false);
    }
  }

  async function bringSaveBack(a: Aside) {
    const answer = await ask({
      title: "Bring these changes back?",
      text: `This is ${asideLine(a)}. The saved changes you have now are set aside, and you can bring them back the same way.`,
      choices: [
        { id: "yes", label: "Bring them back", primary: true },
        { id: "cancel", label: "Cancel" },
      ],
    });
    if (answer !== "yes") return;
    setBusy(true);
    setNote(null);
    try {
      await bringBack(a.name);
      setNote({ ok: true, text: "Your changes are back. They are not in the game until you pack again." });
    } catch (e) {
      setNote({ ok: false, text: String(e) });
    } finally {
      setBusy(false);
      void load();
    }
  }

  async function free(s: NonNullable<AddonsInfo["for_saves"]>) {
    if ((await ask(freeQuestion(s))) !== "yes") return;
    setBusy(true);
    setNote(null);
    try {
      const r = await editCall("backups_free");
      setNote({ ok: !r.left, text: freedText(r) });
    } catch (e) {
      setNote({ ok: false, text: String(e) });
    } finally {
      setBusy(false);
      void load();
    }
  }

  const box = bare ? "game-test" : "vo-pack game-test";
  const title = bare ? null : <h3 className="sec-title">Test in game</h3>;
  if (err) return <div className={box}>{title}<p className="small vfx-err">{err}</p></div>;
  if (!info) return null;
  const edits = editTotal(info);
  const nothing = info.game && !edits;
  const existing = info.paks.find((p) => p.name === name);
  // It would take the files out of the mod you have open, not out of a copy.
  const strips = omitMedia && !!info.opened && name === info.opened;
  const kept = backupChoices(info);
  const asides = info.asides ?? [];
  const others = info.paks.filter((p) => p.name !== info.opened);

  return (
    <div className={box}>
      {title}
      {!info.dir ? (
        <p className="small status">The game's addons folder was not found. It is the folder "addons" next to the game's pak01_dir.vpk: make it if it is not there, then open the game's pak01_dir.vpk or your mod.</p>
      ) : (
        <>
          <p className="small muted" title="Packs your mod with every edit into the game's addons folder, then starts Deadlock.">
            {packLine(info)}
          </p>
          {!info.game && <p className="small muted">Files identical to the linked game are left out.</p>}
          <label className="small gt-save">
            <span>Mod name</span>
            <input value={modName} placeholder="Name your mod" onChange={(e) => setModName(e.target.value)} />
          </label>
          <label className="small gt-save">
            <span>Save as</span>
            <select value={name} onChange={(e) => setChoice({ vpk: info.vpk, name: e.target.value })}>
              {info.opened && <option value={info.opened}>{info.opened} (replace, backup kept)</option>}
              {info.free && <option value={info.free}>{info.free} (new)</option>}
              {others.map((p) => (
                <option key={p.name} value={p.name}>
                  {p.name} ({p.mine ? "you packed this, replace it" : "replace other mod"}, {mb(p.bytes)})
                </option>
              ))}
            </select>
          </label>
          {existing && existing.name !== info.opened && !existing.mine && (
            <p className="small status">That file is another mod in your game. A copy of it is kept (see Backups below), but the mod stops loading until you put it back.</p>
          )}
          {name === info.free && info.paks.length > 0 && (
            <p className="small muted">If another pak in addons changes the same files, the lower number wins.</p>
          )}
          <label className="small gt-tick" title="For a model swap: leaves out the mod's own voicelines and UI images wherever the game has a file of the same name. Your edits and files with new names stay in.">
            <input type="checkbox" checked={omitMedia} onChange={(e) => setOmitMedia(e.target.checked)} /> Leave out the mod's own voice and UI files
          </label>
          {strips && <p className="small status">This would remove them from the mod you have open. Pick another pak name to test it. The zip export is fine.</p>}
          {info.running && <p className="small status">{runningText(info, name)}</p>}
          {!info.enabled && <p className="small status">The game's gameinfo.gi does not load citadel/addons, so the game will not see the pack.</p>}
          <label className="small gt-tick">
            <input type="checkbox" checked={launch} disabled={info.running} onChange={(e) => setStartsGame(e.target.checked)} /> Start Deadlock after
          </label>
          <div className="gt-row">
            <button className="primary" disabled={busy || nothing || strips || !name || !modName.trim()} onClick={go} title={!modName.trim() ? "Name the mod first" : edits ? "" : "Install the existing mod files"}>
              {unsaved ? "Save, then " : ""}
              {lower(unsaved, launch && !info.running ? "Pack and start Deadlock" : "Pack into addons")}
            </button>
            {!modName.trim() && !nothing && !strips && <span className="small muted">Name the mod first.</span>}
          </div>
          <button className="ghost" disabled={busy || unsaved || nothing} onClick={exportDmm} title={unsaved ? "Save your changes first (Ctrl+S)" : "A .zip with your mod's VPK inside, for Deadlock Mod Manager's Add Local Mod (or to share)"}>
            Export for Mod Manager (.zip)…
          </button>
        </>
      )}
      {kept.length + asides.length > 0 && (
        <details className="small">
          <summary>Backups{kept.length > 0 && ` (${backupsSize(kept)})`}</summary>
          {kept.length > 0 && <p className="small muted">Copies of the files your packs replaced, in {info.dir}. Files that are not from Deadforge are never deleted. Of your own earlier packs the newest 3 stay for each pak. Packing again deletes older ones, except each one that changes you saved were made on.</p>}
          {(info.lost ?? []).map((pak) => (
            <p key={pak} className="small status">{pak}: no copy of what was here before Deadforge.</p>
          ))}
          {kept.map((b) => (
            <div key={b.name} className="gt-backup">
              <span>
                {b.name} ({b.what}, {mb(b.bytes)})
              </span>
              <button className="ghost" disabled={busy} onClick={() => putBack(b)}>
                Put back
              </button>
            </div>
          ))}
          {info.for_saves && (
            <div className="gt-backup">
              <span>{forSavesLine(info.for_saves)}</span>
              <button className="ghost" disabled={busy} onClick={() => void free(info.for_saves!)}>
                Delete them…
              </button>
            </div>
          )}
          {asides.length > 0 && <p className="small muted">Changes of this mod that you saved and that were set aside:</p>}
          {asides.map((a) => (
            <div key={a.name} className="gt-backup">
              <span>{asideLine(a)}</span>
              <button className="ghost" disabled={busy || unsaved} title={unsaved ? "Save your changes first (Ctrl+S)" : ""} onClick={() => bringSaveBack(a)}>
                Bring back
              </button>
            </div>
          ))}
        </details>
      )}
      {note && <p ref={said} className={"small gt-note " + (note.ok ? "" : "vfx-err")}>{note.text}</p>}
    </div>
  );
}
