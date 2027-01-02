import type { Opened } from "./Browser";
import { useModLabels } from "../lib/modLabel";
import { ago, mods, useHomeInfo } from "./Home";
import logoUrl from "../assets/logo.png";
import { MENU, pageInfo, type PageId } from "../lib/pages";
import { shortFolder } from "../lib/recent";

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
  const { recent, game, found, asking } = useHomeInfo(active, opened, epoch);
  // The open one is the first line of the menu.
  const others = recent.filter((r) => r.path !== opened?.path).slice(0, 5);
  const nameOf = useModLabels([...(opened ? [opened.path] : []), ...others.map((r) => r.path)]);
  const dir = game?.dir ?? found?.dir ?? null;
  const count = game?.dir ? game.paks.length : (found?.mods ?? 0);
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
                Resume <span className="mm-file">{nameOf(opened.path)}</span>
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
        {others.length > 0 && (
          <section className="mm-recent">
            <h2>Recent mods</h2>
            {others.map((r) => (
              <button key={r.path} className="mm-row" onClick={() => openVpk(r.path)} title={r.path}>
                <b>{nameOf(r.path)}</b>
                <span>{shortFolder(r.path)}</span>
                <i>{ago(r.at)}</i>
              </button>
            ))}
          </section>
        )}
        <p className="mm-state" role="status">
          <span className={"dot" + (!dir ? "" : game?.running || (game?.dir && !game.enabled) ? " warn" : " on")} />
          {asking && !dir
            ? "Looking for Deadlock…"
            : !dir
              ? "Deadlock was not found yet"
              : game?.running
                ? "Deadlock is running"
                : game?.dir && !game.enabled
                  ? "Deadlock does not load mods yet. Test in game sets that up."
                  : `Deadlock found, ${count ? mods(count) : "no mods turned on"}`}
        </p>
      </aside>
    </div>
  );
}
