import { useState } from "react";
import { call, showError } from "../lib/call";
import { editCall } from "../lib/editCall";
import { confirm } from "@tauri-apps/plugin-dialog";
import { ChevronLeft, ChevronUp, ExternalLink, FolderOpen, Heart, PackagePlus, Redo2, ShoppingBag, Undo2 } from "lucide-react";
import { recentVpks, type Opened } from "../pages/Browser";
import { openMenu, type MenuItem } from "./ContextMenu";
import { CacheStatus } from "./GameCache";
import { fileCount } from "./fileTypes";
import { toVpk } from "../lib/extract";
import { useEditState } from "../lib/edits";
import { PAGES, pageInfo, type PageId } from "../lib/pages";
import { isGamePak } from "../lib/recent";
import { useUndoPeek } from "../lib/undo";

const fileName = (p: string) => p.split(/[\\/]/).pop() ?? p;
const ask = (what: "undo" | "redo") => window.dispatchEvent(new CustomEvent("df-do", { detail: what }));

export const MOD_SITES = [
  { id: "deadlocker", name: "Deadlocker", url: "deadlocker.net" },
  { id: "divineskins", name: "Divine Skins", url: "divineskins.gg" },
];
export const openSite = (id: string) => call("open_link", { which: id }).catch((e) => showError(e));

/** Along the bottom of every page: back to the menu, the other pages, the opened mod and what can be done with it. */
export default function BottomBar({
  page,
  go,
  opened,
  epoch,
  openVpk,
  toCache,
}: {
  page: PageId;
  go: (id: PageId) => void;
  opened: Opened | null;
  epoch: number;
  openVpk: (path?: string) => void;
  toCache: () => void;
}) {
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
  const about = opened && `${fileCount(opened.files)}${opened.game ? " · game linked" : isGamePak(opened.path) ? " · the game's own" : " · no game VPK"}`;
  return (
    <footer className="bar">
      {page !== "home" && (
        <>
          <button className="bar-back" onClick={() => go("home")}>
            <ChevronLeft size={18} /> <span>Back to main menu</span>
          </button>
          <nav className="bar-pages" aria-label="Pages">
            {PAGES.filter((p) => p.id !== "home").map((p) => (
              <button
                key={p.id}
                className={p.id === page ? "on" : ""}
                aria-current={p.id === page ? "page" : undefined}
                aria-label={p.label}
                title={p.needsVpk && !opened ? `${p.label}: open a VPK first` : `${p.label}: ${p.hint}`}
                onClick={() => go(p.id)}
              >
                <p.icon size={17} />
              </button>
            ))}
          </nav>
          <b className="bar-title">{pageInfo(page).label}</b>
        </>
      )}
      <div className="bar-mod" data-tour="opened" title={opened ? `${opened.path}\n${about}` : undefined}>
        <span className={"dot" + (opened ? " on" : "")} />
        <span className="bar-mod-name">{opened ? fileName(opened.path) : "No mod open"}</span>
        {about && <span className="bar-mod-about">{about}</span>}
      </div>
      <CacheStatus onClick={toCache} />
      <div className="bar-tools">
        <button disabled={!next.undo && !st?.undo} onClick={() => ask("undo")} title="Undo (Ctrl+Z)" aria-label="Undo">
          <Undo2 size={16} />
        </button>
        <button disabled={!next.redo} onClick={() => ask("redo")} title="Redo (Ctrl+Y)" aria-label="Redo">
          <Redo2 size={16} />
        </button>
        <button onClick={(e) => openMenu(e, sites)} title="Looking for mods?" aria-label="Looking for mods?">
          <ShoppingBag size={16} />
        </button>
        <button className="bar-kofi" onClick={() => call("open_kofi").catch(() => {})} title="Help pay for my guitar (ko-fi.com/ceerel)" aria-label="Help pay for my guitar">
          <Heart size={16} />
        </button>
        <button className="bar-word" disabled={!opened || packing} onClick={(e) => openMenu(e, outs())} title={opened ? "Save the mod, or only your changes, as a VPK" : "Open a VPK first"}>
          <PackagePlus size={16} /> <span>{packing ? "Writing…" : "Extract to VPK…"}</span>
        </button>
        <span className="bar-open">
          <button className="bar-word" onClick={() => openVpk()} title="Open a VPK (Ctrl+O)">
            <FolderOpen size={16} /> <span>Open VPK…</span>
          </button>
          <button onClick={(e) => openMenu(e, opens())} title="VPKs opened before" aria-label="VPKs opened before">
            <ChevronUp size={14} />
          </button>
        </span>
      </div>
    </footer>
  );
}
