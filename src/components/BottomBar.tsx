import { ChevronLeft, Heart, ShoppingBag } from "lucide-react";
import { call } from "../lib/call";
import type { Opened } from "../pages/Browser";
import { openMenu } from "./ContextMenu";
import { CacheStatus } from "./GameCache";
import { sites } from "./SideTools";
import { fileCount } from "./fileTypes";
import { PAGES, pageInfo, type PageId } from "../lib/pages";
import { isGamePak } from "../lib/recent";
import { useModLabels } from "../lib/modLabel";

/** The GMod theme's bar along the bottom of every page: back to the menu, the other pages, the opened mod and what can be done with it. */
export default function BottomBar({
  page,
  go,
  opened,
  toCache,
}: {
  page: PageId;
  go: (id: PageId) => void;
  opened: Opened | null;
  toCache: () => void;
}) {
  const nameOf = useModLabels(opened ? [opened.path] : []);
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
                <p.icon size={17} /> <span>{p.label}</span>
              </button>
            ))}
          </nav>
          <b className="bar-title">{pageInfo(page).label}</b>
        </>
      )}
      {page === "home" ? (
        <div className="bar-mod" data-tour="opened" title={opened ? `${opened.path}\n${about}` : undefined}>
          <span className={"dot" + (opened ? " on" : "")} />
          <span className="bar-mod-name">{opened ? nameOf(opened.path) : "No mod open"}</span>
          {about && <span className="bar-mod-about">{about}</span>}
        </div>
      ) : (
        <span className="tb-space" />
      )}
      <CacheStatus onClick={toCache} />
      <div className="bar-tools">
        <button onClick={(e) => openMenu(e, sites())} title="Find mods" aria-label="Find mods">
          <ShoppingBag size={16} />
        </button>
        <button className="bar-kofi" onClick={() => call("open_kofi").catch(() => {})} title="Help pay for my guitar (ko-fi.com/ceerel)" aria-label="Help pay for my guitar">
          <Heart size={16} />
        </button>
      </div>
    </footer>
  );
}
