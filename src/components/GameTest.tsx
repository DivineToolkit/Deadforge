import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { saveEdits, useEditState } from "../lib/edits";
import { save as saveDialog } from "@tauri-apps/plugin-dialog";
import { modTitle, setModTitle } from "../pages/Library";

type AddonsInfo = {
  dir: string | null;
  enabled: boolean;
  paks: { name: string; bytes: number }[];
  opened: string | null;
  free: string | null;
  running: boolean;
  voice_edits: number;
  vfx_edits: number;
  tex_edits?: number;
  anim_edits?: number;
  model_edits?: number;
};
type TestResult = { path: string; files: number; edited: number; bytes: number; backup: string | null; launched: boolean };

const mb = (b: number) => (b / 1024 / 1024).toFixed(1) + " MB";

/**
 * Pack the opened mod with every edit (voicelines and recolors) straight into the game's
 * addons folder, then start Deadlock. `refresh` changes when edits change.
 */
export default function GameTest({ refresh = 0, bare = false }: { refresh?: number; bare?: boolean }) {
  const [info, setInfo] = useState<AddonsInfo | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const [name, setName] = useState<string>("");
  const [launch, setLaunch] = useState(true);
  // What the mod is called in the Mod Library: asked every time you pack.
  const [modName, setModName] = useState("");
  useEffect(() => {
    if (name) setModName((cur) => modTitle(name) ?? cur);
  }, [name]);
  const [busy, setBusy] = useState(false);
  // A model swap that leaves voice and UI to the game or to other mods. Off every time: it drops files.
  const [omitMedia, setOmitMedia] = useState(false);
  const [note, setNote] = useState<{ ok: boolean; text: string } | null>(null);
  // Nothing goes into the game until the changes are saved.
  const es = useEditState(refresh);
  const unsaved = !!es?.dirty;

  const load = () =>
    invoke<AddonsInfo>("game_addons")
      .then((i) => {
        setInfo(i);
        setErr(null);
        // Default: replace the mod you opened when it is already in the game (it is what the
        // game loads now), otherwise the first free pak number.
        setName((cur) => (cur && (i.paks.some((p) => p.name === cur) || cur === i.free) ? cur : i.opened ?? i.free ?? ""));
      })
      .catch((e) => setErr(String(e)));

  useEffect(() => {
    void load();
  }, [refresh]);

  /** A .zip for Deadlock Mod Manager ("Add Local Mod"). */
  async function exportDmm() {
    const base = (modName.trim() || "my_mod").replace(/[\\/:*?"<>|]+/g, "_");
    const out = await saveDialog({ title: "Export for Deadlock Mod Manager", defaultPath: `${base}.zip`, filters: [{ name: "Zip", extensions: ["zip"] }] });
    if (!out) return;
    setBusy(true);
    setNote(null);
    try {
      const r = await invoke<{ path: string; files: number; edited: number; bytes: number }>("export_dmm", { output: out, pakName: name || null, omitBundledMedia: omitMedia });
      if (name) setModTitle(name, modName.trim());
      setNote({
        ok: true,
        text: `Exported ${r.path} (${r.files} files, ${r.edited} edited, ${mb(r.bytes)}). In Deadlock Mod Manager: Add Local Mod, drop this zip in, give it a name.`,
      });
    } catch (e) {
      setNote({ ok: false, text: String(e) });
    } finally {
      setBusy(false);
    }
  }

  async function go() {
    setBusy(true);
    setNote(null);
    try {
      const r = await invoke<TestResult>("test_in_game", { name, launch, omitBundledMedia: omitMedia });
      setModTitle(name, modName.trim());
      setNote({
        ok: true,
        text:
          `Installed ${r.path} (${r.files} files, ${r.edited} edited, ${mb(r.bytes)}).` +
          (r.backup ? ` The old file is kept as ${r.backup}.` : "") +
          (launch ? (r.launched ? " Starting Deadlock through Steam…" : " Could not start Steam: start Deadlock yourself.") : ""),
      });
      void load();
    } catch (e) {
      setNote({ ok: false, text: String(e) });
    } finally {
      setBusy(false);
    }
  }

  const box = bare ? "game-test" : "vo-pack game-test";
  const title = bare ? null : <h3 className="sec-title">Test in game</h3>;
  if (err) return <div className={box}>{title}<p className="small status">{err}</p></div>;
  if (!info) return null;
  const edits = info.voice_edits + info.vfx_edits + (info.tex_edits ?? 0) + (info.anim_edits ?? 0) + (info.model_edits ?? 0);
  const existing = info.paks.find((p) => p.name === name);
  // It would take the files out of the mod you have open, not out of a copy.
  const strips = omitMedia && !!info.opened && name === info.opened;
  const others = info.paks.filter((p) => p.name !== info.opened);

  return (
    <div className={box}>
      {title}
      {!info.dir ? (
        <p className="small status">The game's addons folder was not found. Open your mod with the game VPK under it (Browser page).</p>
      ) : (
        <>
          <p className="small muted" title="Packs your mod with every edit into the game's addons folder, then starts Deadlock.">
            {edits ? `${[info.voice_edits ? `${info.voice_edits} voiceline edit${info.voice_edits === 1 ? "" : "s"}` : "", info.vfx_edits ? `${info.vfx_edits} recolored effect${info.vfx_edits === 1 ? "" : "s"}` : "", info.tex_edits ? `${info.tex_edits} image or title change${info.tex_edits === 1 ? "" : "s"}` : "", info.anim_edits ? `${info.anim_edits} animation graph${info.anim_edits === 1 ? "" : "s"} with swapped clips` : "", info.model_edits ? `${info.model_edits} replaced model${info.model_edits === 1 ? "" : "s"}` : ""].filter(Boolean).join(", ")} go into the game.` : "No new edits. Installs the existing mod files."}
          </p>
          <p className="small muted">Files identical to the linked game are left out.</p>
          <label className="small gt-save">
            Mod name{" "}
            <input value={modName} placeholder="What is this mod called?" onChange={(e) => setModName(e.target.value)} />
          </label>
          <label className="small gt-save">
            Save as{" "}
            <select value={name} onChange={(e) => setName(e.target.value)}>
              {info.opened && <option value={info.opened}>{info.opened} (replace, backup kept)</option>}
              {info.free && <option value={info.free}>{info.free} (new)</option>}
              {others.map((p) => (
                <option key={p.name} value={p.name}>
                  {p.name} (replace other mod, {mb(p.bytes)})
                </option>
              ))}
            </select>
          </label>
          {existing && existing.name !== info.opened && (
            <p className="small status">That file is another mod in your game. It is kept as {existing.name}.bak, but the mod stops loading until you put it back.</p>
          )}
          {!info.opened && name === info.free && info.paks.length > 0 && (
            <p className="small muted">If another pak in addons changes the same files, the lower number wins.</p>
          )}
          <label className="small" title="For a model swap: leaves out the mod's own voicelines and UI images wherever the game has a file of the same name. Your edits and files with new names stay in.">
            <input type="checkbox" checked={omitMedia} onChange={(e) => setOmitMedia(e.target.checked)} /> leave out the mod's own voice and UI files
          </label>
          {strips && <p className="small status">This would remove them from the mod you have open. Pick another pak name to test it. The zip export is fine.</p>}
          {info.running && <p className="small status">Deadlock is running. Close it first: it only reads addons when it starts, and it may hold the file.</p>}
          {!info.enabled && <p className="small status">The game's gameinfo.gi does not load citadel/addons, so the game will not see the pack.</p>}
          {unsaved && (
            <div className="save-gate">
              <span>Save your changes before they go into the pak.</span>
              <button className="small-btn primary" onClick={() => saveEdits().catch((e) => setNote({ ok: false, text: String(e) }))}>
                Save changes
              </button>
            </div>
          )}
          <div className="gt-row">
            <button className="primary" disabled={busy || unsaved || strips || !name || !modName.trim()} onClick={go} title={unsaved ? "Save your changes first (Ctrl+S)" : !modName.trim() ? "Name the mod first" : edits ? "" : "Install the existing mod files"}>
            {busy ? "Packing…" : launch ? "Pack and start Deadlock" : "Pack into addons"}
          </button>
  <label className="small">
            <input type="checkbox" checked={launch} onChange={(e) => setLaunch(e.target.checked)} /> start Deadlock after
          </label>
          </div>
          <button className="ghost" disabled={busy || unsaved} onClick={exportDmm} title={unsaved ? "Save your changes first (Ctrl+S)" : "A .zip with your mod's VPK inside, for Deadlock Mod Manager's Add Local Mod (or to share)"}>
            Export for Mod Manager (.zip)…
          </button>
        </>
      )}
      {note && <p className={"small " + (note.ok ? "" : "status")}>{note.text}</p>}
    </div>
  );
}
