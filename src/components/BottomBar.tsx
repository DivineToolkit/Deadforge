import { ChevronLeft, ChevronUp, FolderOpen, Heart, PackagePlus, Redo2, ShoppingBag, Undo2 } from "lucide-react";
import { call } from "../lib/call";
import type { Opened } from "../pages/Browser";
import { openMenu } from "./ContextMenu";
import { CacheStatus } from "./GameCache";
import { useSideTools } from "./SideTools";
import { fileCount } from "./fileTypes";
import { PAGES, pageInfo, type PageId } from "../lib/pages";
import { isGamePak } from "../lib/recent";

const fileName = (p: string) => p.split(/[\\/]/).pop() ?? p;

/** The GMod theme's bar along the bottom of every page: back to the menu, the other pages, the opened mod and what can be done with it. */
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
  const { opens, outs, sites, packing, canUndo, canRedo, ask } = useSideTools(opened, epoch, openVpk);
  const about = opened && `${fileCount(opened.files)}${opened.game ? " · game linked" : isGamePak(opened.path) ? " · the game's own" : " · no game VPK"}`;
  return (
    <footer className="bar">
      {page !== "home" && (
        <>
          <button className="bar-back" title="Back to main menu" aria-label="Back to main menu" onClick={() => go("home")}>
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
        <button disabled={!canUndo} onClick={() => ask("undo")} title="Undo (Ctrl+Z)" aria-label="Undo">
          <Undo2 size={16} />
        </button>
        <button disabled={!canRedo} onClick={() => ask("redo")} title="Redo (Ctrl+Y)" aria-label="Redo">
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
