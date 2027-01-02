import { useState } from "react";
import { call, showError } from "../lib/call";
import { editCall } from "../lib/editCall";
import { confirm } from "@tauri-apps/plugin-dialog";
import { ExternalLink, FileDiff, FolderOpen, Heart, History, Package, Replace, ShoppingBag } from "lucide-react";
import { recentVpks, type Opened } from "../pages/Browser";
import { openMenu, type MenuItem } from "./ContextMenu";
import { toVpk } from "../lib/extract";
import { useEditState } from "../lib/edits";
import { useModLabels } from "../lib/modLabel";
import { stem } from "../lib/modNames";

export const MOD_SITES = [
  { id: "deadlocker", name: "Deadlocker", url: "deadlocker.net" },
  { id: "divineskins", name: "Divine Skins", url: "divineskins.gg" },
];
export const openSite = (id: string) => call("open_link", { which: id }).catch((e) => showError(e));

export const sites = (): MenuItem[] => [{ title: "Find mods to download" }, ...MOD_SITES.map((s) => ({ label: `${s.name} (${s.url})`, icon: ExternalLink, run: () => void openSite(s.id) }))];

/** The menus of the opened mod: open another one, and write this one to a file. */
export function useSideTools(opened: Opened | null, epoch: number, openVpk: (path?: string) => void) {
  const st = useEditState(epoch);
  const [packing, setPacking] = useState(false);
  const base = opened ? stem(opened.path) : "mod";
  const recent = recentVpks().filter((r) => r.path !== opened?.path).slice(0, 6);
  const nameOf = useModLabels(recent.map((r) => r.path));
  const opens = (): MenuItem[] => [
    { label: "Open a VPK…", icon: FolderOpen, keys: "Ctrl+O", run: () => openVpk() },
    ...(recent.length ? (["line", { title: "Opened before" }] as MenuItem[]) : []),
    ...recent.map((r) => ({ label: nameOf(r.path), icon: History, run: () => openVpk(r.path) })),
  ];
  // The button is off while a pack runs: a second one could write the same file.
  const pack = (onlyEdits: boolean, omitBundledMedia = false) => {
    setPacking(true);
    return toVpk(onlyEdits ? `${base}_changes` : omitBundledMedia ? `${base}_swap` : base,
      // As on the pages: the save check and the question about effects that never play.
      (output) => editCall("pack_vpk", { output, onlyEdits, omitBundledMedia }), "pack").finally(() => setPacking(false));
  };
  const packSwap = async () => {
    const ok = await confirm(
      "Leave out this mod's own voicelines and UI images (icons, portraits, store art) wherever the game has a file of the same name?\n\nOther mods, or the game, then supply them. Images and voicelines you edited here, and files with new names, stay in.",
      { title: "Skip bundled voice and UI overrides" },
    );
    if (ok) await pack(false, true);
  };
  const outs = (): MenuItem[] => [
    { title: opened?.game ? "Save as a VPK (game defaults are excluded)" : "Save as a VPK" },
    { label: "The mod with your changes…", icon: Package, run: () => void pack(false) },
    { label: st?.edits ? "Only your changes…" : "Only your changes (none yet)", icon: FileDiff, off: !st?.edits, run: () => void pack(true) },
    ...(opened?.game ? ([{ label: "Model swap, without its voice and UI files…", icon: Replace, run: () => void packSwap() }] as MenuItem[]) : []),
  ];
  return { opens, outs, packing };
}

/** At the bottom of the sidebar: where to find mods, and the author's page. */
export default function SideTools() {
  return (
    <div className="side-tools">
      <button className="side-mods" onClick={(e) => openMenu(e, sites())} title="Sites with mods to download">
        <ShoppingBag size={15} /> <span>Find mods</span>
      </button>
      <button className="side-kofi" onClick={() => call("open_kofi").catch(() => {})} title="ko-fi.com/ceerel: Deadforge is made by ceerel">
        <Heart size={15} /> <span>Help pay for my guitar</span>
      </button>
    </div>
  );
}
