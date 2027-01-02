import { useEffect, useState } from "react";
import { Package } from "lucide-react";
import { call } from "../lib/call";
import { recentVpks, type Opened, type Recent } from "./Browser";
import HomeArt from "../components/HomeArt";
import { hasArt, ThemeArt } from "../components/ThemeArt";
import { useSettings } from "../lib/settings";
import { editsCard, type AddonsInfo } from "../lib/pack";
import { useEditAnswer } from "../lib/edits";
import { modHeroes, useModLabels } from "../lib/modLabel";
import { savedGame } from "../lib/gamePath";
import { pageInfo, type PageId } from "../lib/pages";
import { fileCount } from "../components/fileTypes";
import { isGamePak, shortFolder } from "../lib/recent";
import "./home.css";

export const mods = (n: number) => `${n} mod${n === 1 ? "" : "s"} turned on`;
export const fileName = (p: string) => p.split(/[\\/]/).pop() ?? p;
export function ago(t: number) {
  const m = Math.round((Date.now() - t) / 60000);
  if (m < 1) return "just now";
  if (m < 60) return `${m} min ago`;
  const h = Math.round(m / 60);
  if (h < 24) return `${h} h ago`;
  const d = Math.round(h / 24);
  return d === 1 ? "yesterday" : `${d} days ago`;
}

/** What can be changed, in the order people ask for it. */
const TOOLS: PageId[] = ["vfx", "voicelines", "images", "select", "effects", "anims", "physics", "extract"];

const greeting = (h = new Date().getHours()) => (h >= 5 && h < 12 ? "Good morning" : h >= 12 && h < 18 ? "Good afternoon" : "Good evening");
/** What Home shows of the recent mods, the edits and the game. */
export function useHomeInfo(active: boolean, opened: Opened | null, epoch: number) {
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
        return call("library_scan", { gameVpk: savedGame() }).then((l) => setFound({ dir: l.dir, mods: l.paks.filter((p) => p.enabled).length }));
      })
      .catch(() => setFound(null))
      .finally(() => setAsking(false));
  }, [active, opened]);

  const answer = useEditAnswer(epoch);
  const card = editsCard(opened != null, answer.state, answer.failed);
  return { recent, game, found, asking, card };
}

export default function Home({ active, opened, epoch, go, openVpk }: { active: boolean; epoch: number; opened: Opened | null; go: (id: PageId) => void; openVpk: (path?: string) => void }) {
  const { theme, userName } = useSettings();
  const { recent, game, found, asking, card } = useHomeInfo(active, opened, epoch);
  const addons = game?.dir ?? found?.dir ?? null;
  // The game's files lie beside the addons folder: a new mod can be made from them alone.
  const pak = addons?.replace(/([\\/])addons[\\/]?$/i, "$1pak01_dir.vpk");
  const others = recent.filter((r) => r.path !== opened?.path).slice(0, 5);
  const count = game?.dir ? game.paks.length : (found?.mods ?? 0);
  const nameOf = useModLabels([...(opened ? [opened.path] : []), ...others.map((r) => r.path)]);

  return (
    <div className="home">
      <section className="hero">
        <div className="hero-text">
          <p className="hm-hi">{userName ? `${greeting()}, ${userName}` : greeting()}</p>
          {opened ? (
            <>
              <h1 title={opened.path}>{nameOf(opened.path)}</h1>
              <p>{card.edits ? `${card.edits} file${card.edits === 1 ? "" : "s"} changed${card.text ? `: ${card.text}` : ""}.` : `${fileCount(opened.files)}, nothing changed yet.`}</p>
            </>
          ) : (
            <>
              <h1>
                Make Deadlock <span>yours</span>
              </h1>
              <p>Open a mod to change it, or make a new one from the game's own files.</p>
            </>
          )}
          <div className="hero-actions">
            <button className={opened ? "" : "primary"} onClick={() => openVpk()} title="Open a .vpk or .zip (Ctrl+O)">
              {opened ? "Open another mod…" : "Open a mod…"}
            </button>
            {pak && pak !== addons && !(opened && isGamePak(opened.path)) && <button onClick={() => openVpk(pak)}>New mod from the game</button>}
            {opened && <button onClick={() => go("browser")}>See its files</button>}
          </div>
        </div>
        {hasArt(theme) ? <ThemeArt theme={theme} /> : <HomeArt hero={(opened && modHeroes(opened.path)[0]) || null} mod={opened?.path ?? null} />}
      </section>

      <section>
        <h2 className="home-h">What do you want to change?</h2>
        <div className="tiles">
          {TOOLS.map((id) => {
            const p = pageInfo(id);
            return (
              <button key={id} className="tile" onClick={() => go(id)}>
                <p.icon size={20} strokeWidth={1.8} />
                <span className="tile-title">{p.label}</span>
                <span className="tile-text">{p.hint}</span>
              </button>
            );
          })}
        </div>
      </section>

      {others.length > 0 && (
        <section>
          <h2 className="home-h">Opened before</h2>
          <div className="hm-recent">
            {others.map((r) => (
              <button key={r.path} onClick={() => openVpk(r.path)} title={r.path}>
                <Package size={16} />
                <b>{nameOf(r.path)}</b>
                <span>{shortFolder(r.path)}</span>
                <small>{ago(r.at)}</small>
              </button>
            ))}
          </div>
        </section>
      )}

      <p className="hm-game" role="status">
        <span className={"dot" + (addons ? " on" : "")} />
        {asking && !addons
          ? "Looking for Deadlock…"
          : !addons
            ? "Deadlock was not found. It is found once a mod is open together with the game's files."
            : game?.dir && !game.enabled
              ? "Deadlock does not load mods yet. Test in game sets that up."
              : `Deadlock found${game?.running ? " and running" : ""}, with ${count ? mods(count) : "no mods turned on"}.`}
        {addons && (
          <button className="link-btn" onClick={() => go("mods")}>
            Your mods
          </button>
        )}
      </p>
    </div>
  );
}
