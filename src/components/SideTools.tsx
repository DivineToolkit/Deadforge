import { useState } from "react";
import { call, showError } from "../lib/call";
import { editCall } from "../lib/editCall";
import { confirm } from "@tauri-apps/plugin-dialog";
import { ChevronDown, ExternalLink, FolderOpen, Heart, PackagePlus, Redo2, ShoppingBag, Undo2 } from "lucide-react";
import { recentVpks, type Opened } from "../pages/Browser";
import { openMenu, type MenuItem } from "./ContextMenu";
import { toVpk } from "../lib/extract";
import { useEditState } from "../lib/edits";
import { useUndoPeek } from "../lib/undo";

const fileName = (p: string) => p.split(/[\\/]/).pop() ?? p;
const ask = (what: "undo" | "redo") => window.dispatchEvent(new CustomEvent("df-do", { detail: what }));

export const MOD_SITES = [
  { id: "deadlocker", name: "Deadlocker", url: "deadlocker.net" },
  { id: "divineskins", name: "Divine Skins", url: "divineskins.gg" },
];
export const openSite = (id: string) => call("open_link", { which: id }).catch((e) => showError(e));

/** What the sidebar and the bottom bar can do with the opened mod: the menus, and undo and redo. */
export function useSideTools(opened: Opened | null, epoch: number, openVpk: (path?: string) => void) {
  const st = useEditState(epoch);
  const next = useUndoPeek();
  const [packing, setPacking] = useState(false);
  const base = opened ? fileName(opened.path).replace(/(_dir)?\.(vpk|zip)$/i, "") : "mod";
  const recent = recentVpks().filter((r) => r.path !== opened?.path);
  const opens = (): MenuItem[] => [
    { label: "Open a VPK…", icon: FolderOpen, keys: "Ctrl+O", run: () => openVpk() },
    ...(recent.length ? (["line", { title: "Opened before" }] as MenuItem[]) : []),
    ...recent.slice(0, 6).map((r) => ({ label: r.path.split(/[\\/]/).slice(-2).join(" / "), run: () => openVpk(r.path) })),
  ];
  // The button is off while a pack runs: a second one could write the same file.
  const pack = (onlyEdits: boolean, omitBundledMedia = false) => {
    setPacking(true);
    return toVpk(onlyEdits ? `${base}_changes` : omitBundledMedia ? `${base}_swap` : base,
      // As on the pages: the save check and the question about effects that never play.
      (output) => editCall("pack_vpk", { output, onlyEdits, omitBundledMedia })).finally(() => setPacking(false));
  };
  const packSwap = async () => {
    const ok = await confirm(
      "Leave out this mod's own voicelines and UI images (icons, portraits, store art) wherever the game has a file of the same name?\n\nOther mods, or the game, then supply them. Images and voicelines you edited here, and files with new names, stay in.",
      { title: "Skip bundled voice and UI overrides" },
    );
    if (ok) await pack(false, true);
  };
  const outs = (): MenuItem[] => [
    { title: opened?.game ? "Game defaults are excluded" : "Extract to VPK" },
    { label: "Mod files and your changes", icon: PackagePlus, run: () => void pack(false) },
    {
      label: st?.edits ? "Only your edits" : "Only your edits (nothing yet)",
      icon: PackagePlus,
      off: !st?.edits,
      run: () => void pack(true),
    },
    ...(opened?.game ? ([
      "line",
      { title: "Model swap · keeps your edits" },
      { label: "Skip bundled voice and UI overrides", icon: PackagePlus, run: () => void packSwap() },
    ] as MenuItem[]) : []),
  ];
  const sites: MenuItem[] = [{ title: "Looking for mods?" }, ...MOD_SITES.map((s) => ({ label: `${s.name} (${s.url})`, icon: ExternalLink, run: () => void openSite(s.id) }))];
  return { opens, outs, sites, packing, canUndo: !!next.undo || !!st?.undo, canRedo: !!next.redo, ask };
}

/** At the bottom of the sidebar, so on every page: open a VPK, undo, extract, find mods, support the author. */
export default function SideTools({ opened, epoch, openVpk }: { opened: Opened | null; epoch: number; openVpk: (path?: string) => void }) {
  const { opens, outs, sites, packing, canUndo, canRedo, ask } = useSideTools(opened, epoch, openVpk);
  return (
    <div className="side-tools">
      <div className="side-open">
        <button className={opened ? "" : "primary"} onClick={() => openVpk()} title="Open a VPK (Ctrl+O)">
          <FolderOpen size={14} /> <span>Open VPK…</span>
        </button>
        <button className="side-more" onClick={(e) => openMenu(e, opens())} title="VPKs opened before" aria-label="VPKs opened before">
          <ChevronDown size={14} />
        </button>
      </div>
      <button disabled={!opened || packing} onClick={(e) => openMenu(e, outs())} title={opened ? "Save the mod, or only your changes, as a VPK" : "Open a VPK first"}>
        <PackagePlus size={14} /> <span>{packing ? "Writing…" : "Extract to VPK…"}</span>
      </button>
      <div className="side-undo">
        <button disabled={!canUndo} onClick={() => ask("undo")} title="Undo (Ctrl+Z)">
          <Undo2 size={14} /> <span>Undo</span>
        </button>
        <button disabled={!canRedo} onClick={() => ask("redo")} title="Redo (Ctrl+Y)">
          <Redo2 size={14} /> <span>Redo</span>
        </button>
      </div>
      <button className="side-mods" onClick={(e) => openMenu(e, sites)} title="Sites with mods to download">
        <ShoppingBag size={14} /> <span>Looking for mods?</span>
      </button>
      <button className="side-kofi" onClick={() => call("open_kofi").catch(() => {})} title="ko-fi.com/ceerel: Deadforge is made by ceerel">
        <Heart size={14} /> <span>Help pay for my guitar</span>
      </button>
    </div>
  );
}
