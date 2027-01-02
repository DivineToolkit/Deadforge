import { useEffect, useState } from "react";
import { Archive, ChevronDown, Package, PackageOpen, Play, Share, X } from "lucide-react";
import type { Opened } from "../pages/Browser";
import { fileCount } from "./fileTypes";
import { isGamePak } from "../lib/recent";
import { OnPage } from "../lib/onPage";
import { openMenu } from "./ContextMenu";
import EditBar from "./EditBar";
import GameTest from "./GameTest";
import Safe from "./Safe";
import { useSideTools } from "./SideTools";
import { useModLabels } from "../lib/modLabel";

const SHOW = "df-test";
/** Opens the "Test in game" panel from anywhere. */
export const showTest = () => window.dispatchEvent(new Event(SHOW));

/**
 * Above every page: the opened mod, its changes, and what to do with it once it is ready. Each of
 * these is here once, so the pages hold nothing but their own work.
 */
export default function TopBar({ opened, epoch, openVpk, plain }: { opened: Opened | null; epoch: number; openVpk: (path?: string) => void; /** Only the changes: the main menu shows the rest itself. */ plain?: boolean }) {
  const nameOf = useModLabels(opened ? [opened.path] : []);
  const { opens, outs, packing } = useSideTools(opened, epoch, openVpk);
  // Built when it is first opened, and kept: a pack goes on when the panel is closed.
  const [test, setTest] = useState<"never" | "open" | "closed">("never");
  const open = test === "open" && opened != null;
  const close = () => setTest((t) => (t === "never" ? t : "closed"));
  useEffect(() => {
    const on = () => setTest("open");
    window.addEventListener(SHOW, on);
    return () => window.removeEventListener(SHOW, on);
  }, []);
  useEffect(() => {
    if (!open) return;
    const key = (e: KeyboardEvent) => e.key === "Escape" && !e.defaultPrevented && !document.querySelector(".ask-dim, .ctx") && close();
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  }, [open]);
  const about = opened && `${fileCount(opened.files)}, ${opened.game ? "game files linked" : isGamePak(opened.path) ? "the game's own file" : "no game file linked"}`;
  return (
    <>
      <header className={"topbar" + (plain ? " plain" : "")}>
        {!plain && (
          <button className={"tb-mod" + (opened ? "" : " none")} data-tour="opened" onClick={(e) => openMenu(e, opens())} title={opened ? `${opened.path}\n${about}` : "Open a mod (Ctrl+O)"}>
            <Package size={16} />
            <b>{opened ? nameOf(opened.path) : "Open a mod"}</b>
            <ChevronDown size={14} />
          </button>
        )}
        <span className="tb-space" />
        <EditBar epoch={epoch} opened={opened != null} />
        {!plain && opened && (
          <>
            <button className="tb-out" disabled={packing} onClick={(e) => openMenu(e, [...outs(), "line", { label: "Zip for Mod Manager…", icon: Archive, run: showTest }])} title="Save the mod, or only your changes, as a file">
              <Share size={15} /> <span>{packing ? "Writing…" : "Export"}</span>
            </button>
            <button className={"primary tb-test" + (open ? " on" : "")} aria-expanded={open} data-tour="test" onClick={() => (open ? close() : setTest("open"))} title="Put your changes into the game and start it">
              <Play size={15} /> <span>Test in game</span>
            </button>
          </>
        )}
      </header>
      {test !== "never" && opened && (
        <aside className="drawer" hidden={!open} role="dialog" aria-label="Test in game">
          <div className="drawer-head">
            <PackageOpen size={16} />
            <h2>Test in game</h2>
            <button className="icon-btn" onClick={close} title="Close (Esc)" aria-label="Close">
              <X size={16} />
            </button>
          </div>
          <Safe panel>
            <OnPage.Provider value={open}>
              <GameTest refresh={epoch} bare />
            </OnPage.Provider>
          </Safe>
        </aside>
      )}
    </>
  );
}
