import { useEffect, useState } from "react";
import { call } from "../lib/call";
import { recentVpks, type Opened, type Recent } from "./Browser";
import logoUrl from "../assets/logo.png";
import { MENU, pageInfo, type PageId } from "../lib/pages";
import { editsCard, type AddonsInfo } from "../lib/pack";
import { useEditAnswer } from "../lib/edits";
import { isGamePak, shortFolder } from "../lib/recent";

const mods = (n: number) => `${n} mod${n === 1 ? "" : "s"} in addons`;
const gameVpk = () => {
  try {
    return localStorage.getItem("dl.gameVpk");
  } catch {
    return null;
  }
};
const fileName = (p: string) => p.split(/[\\/]/).pop() ?? p;
function ago(t: number) {
  const m = Math.round((Date.now() - t) / 60000);
  if (m < 1) return "just now";
  if (m < 60) return `${m} min ago`;
  const h = Math.round(m / 60);
  if (h < 24) return `${h} h ago`;
  const d = Math.round(h / 24);
  return d === 1 ? "yesterday" : `${d} days ago`;
}

/** The main menu: everything the app does, in one list over the backdrop. */
export default function Home({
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
  const [recent, setRecent] = useState<Recent[]>([]);
  const [game, setGame] = useState<AddonsInfo | null>(null);
  // Reading the addons takes seconds: an old answer is not shown as the present one.
  const [asking, setAsking] = useState(false);

  // The addons folder, found without an open mod.
  const [found, setFound] = useState<{ dir: string | null; mods: number } | null>(null);

  // Refresh only while Home is on screen: cheap, and nothing polls in the background.
  useEffect(() => {
    if (!active) return;
    setRecent(recentVpks());
    setAsking(true);
    call("game_addons")
      .then((i) => setGame(i as AddonsInfo))
      .catch(() => {
        setGame(null);
        return call("library_scan", { gameVpk: gameVpk() }).then((l) => setFound({ dir: l.dir, mods: l.paks.filter((p) => p.enabled).length }));
      })
      .catch(() => setFound(null))
      .finally(() => setAsking(false));
  }, [active, opened]);

  const answer = useEditAnswer(epoch);
  const card = editsCard(opened != null, answer.state, answer.failed);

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
