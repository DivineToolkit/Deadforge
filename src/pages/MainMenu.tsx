import type { Opened } from "./Browser";
import { ago, fileName, mods, useHomeInfo } from "./Home";
import logoUrl from "../assets/logo.png";
import { MENU, pageInfo, type PageId } from "../lib/pages";
import { isGamePak, shortFolder } from "../lib/recent";

/** Home in the GMod theme: everything the app does, in one list over the backdrop. */
export default function MainMenu({
  active,
  opened,
  epoch,
  go,
  openVpk,
  startTour,
  quit,
}: {
  active: boolean;
  epoch: number;
  opened: Opened | null;
  go: (id: PageId) => void;
  openVpk: (path?: string) => void;
  startTour: () => void;
  quit: () => void;
}) {
  const { recent, game, found, asking, card } = useHomeInfo(active, opened, epoch);
  const item = (id: PageId) => {
    const p = pageInfo(id);
    return (
      <button key={id} className="mm-item" data-tour={id} onClick={() => go(id)} title={p.needsVpk && !opened ? "Open a VPK first" : p.hint}>
        {p.label}
      </button>
    );
  };

  return (
    <div className="mm">
      <div className="mm-left">
        <h1 className="mm-logo">
          <img src={logoUrl} alt="" />
          <span>deadforge</span>
        </h1>
        <nav className="mm-list" aria-label="Main menu">
          <div className="mm-group">
            {opened && (
              <button className="mm-item" onClick={() => go("browser")} title={opened.path}>
                Resume <span className="mm-file">{fileName(opened.path)}</span>
              </button>
            )}
            <button className="mm-item" onClick={() => openVpk()} title="Open a VPK (Ctrl+O)">
              {opened ? "Open another mod" : "Open a mod"}
            </button>
          </div>
          {MENU.map((g) => (
            <div className="mm-group" key={g[0]}>
              {g.map(item)}
            </div>
          ))}
          <div className="mm-group">
            {item("settings")}
            <button className="mm-item" onClick={startTour}>
              Tutorial
            </button>
            <button className="mm-item" onClick={quit}>
              Quit
            </button>
          </div>
        </nav>
      </div>

      <aside className="mm-side">
        <section className="mm-box">
          <h2>Recent mods</h2>
          {recent.length === 0 && <p className="mm-none">Mods you open show up here.</p>}
          <div className="mm-recent">
            {recent.map((r) => (
              <button key={r.path} className={"mm-row" + (opened?.path === r.path ? " on" : "")} onClick={() => (opened?.path === r.path ? go("browser") : openVpk(r.path))} title={r.path}>
                <b>
                  {fileName(r.path)}
                  {isGamePak(r.path) && " · the game's own"}
                </b>
                <span>{shortFolder(r.path)}</span>
                <i>{opened?.path === r.path ? "open now" : ago(r.at)}</i>
              </button>
            ))}
          </div>
        </section>
        <section className="mm-box mm-state">
          <p>
            <span className={"dot" + (card.edits ? " warn" : "")} />
            <b>{card.title}</b>
            <span>{card.text}</span>
          </p>
          <p>
            <span className={"dot" + (game?.dir ? (game.running ? " warn" : " on") : found?.dir ? " on" : "")} />
            <b>{game?.dir ? (game.running ? "Deadlock is running" : "Ready to test") : found?.dir ? "Deadlock found" : "Deadlock not found yet"}</b>
            <span>
              {asking
                ? "Checking…"
                : game?.dir
                  ? `${mods(game.paks.length)}${game.enabled ? "" : " · addons not enabled in gameinfo.gi"}`
                  : found?.dir
                    ? `${mods(found.mods)} · open one to change and test it`
                    : "Found once a mod with the game's files is open."}
            </span>
          </p>
        </section>
      </aside>
    </div>
  );
}
