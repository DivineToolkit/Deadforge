import { useEffect, useState } from "react";
import { AudioLines, FolderOpen, LayoutGrid, Palette, ArrowRight, Clock, Sparkles, type LucideIcon } from "lucide-react";
import { call } from "../lib/call";
import { recentVpks, type Opened, type Recent } from "./Browser";
import { HeroArt } from "../components/ThemeArt";
import { useSettings } from "../lib/settings";
import { editsCard, type AddonsInfo } from "../lib/pack";
import { useEditAnswer } from "../lib/edits";
import { fileCount } from "../components/fileTypes";
import { isGamePak, shortFolder } from "../lib/recent";

type Go = "browser" | "voicelines" | "vfx" | "mods";

export const mods = (n: number) => `${n} mod${n === 1 ? "" : "s"} in addons`;
const gameVpk = () => {
  try {
    return localStorage.getItem("dl.gameVpk");
  } catch {
    return null;
  }
};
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

const TOOLS: { id: Go; title: string; text: string; art: LucideIcon; needsVpk: boolean; later?: boolean }[] = [
  {
    id: "voicelines",
    title: "Voicelines",
    text: "Listen to every line, replace it with your own audio or mute it. Drop several files on a group to spread them.",
    art: AudioLines,
    needsVpk: true,
  },
  {
    id: "vfx",
    title: "Recolor",
    text: "Change the colors of ability effects with a live before and after preview, then save them into the mod.",
    art: Palette,
    needsVpk: true,
  },
  {
    id: "browser",
    title: "VPK Browser",
    text: "Look through every file in a mod, preview textures, models and sounds, and extract what you need.",
    art: FolderOpen,
    needsVpk: false,
  },
  {
    id: "mods",
    title: "Mod Library",
    text: "Every mod in your addons folder, with your own names, thumbnails, authors and licenses.",
    art: LayoutGrid,
    needsVpk: false,
  },
];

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
        return call("library_scan", { gameVpk: gameVpk() }).then((l) => setFound({ dir: l.dir, mods: l.paks.filter((p) => p.enabled).length }));
      })
      .catch(() => setFound(null))
      .finally(() => setAsking(false));
  }, [active, opened]);

  const answer = useEditAnswer(epoch);
  const card = editsCard(opened != null, answer.state, answer.failed);
  return { recent, game, found, asking, card };
}

export default function Home({
  active,
  opened,
  epoch,
  go,
  openVpk,
  startTour,
}: {
  active: boolean;
  epoch: number;
  opened: Opened | null;
  go: (id: Go) => void;
  openVpk: (path?: string) => void;
  startTour?: () => void;
}) {
  const { theme } = useSettings();
  const { recent, game, found, asking, card } = useHomeInfo(active, opened, epoch);

  return (
    <div className="home">
      <section className="hero">
        <div className="hero-text">
          <div className="hero-kicker"><Sparkles size={14} /> Deadforge · Deadlock mod editor</div>
          <h1>
            Make Deadlock <span>yours</span>.
          </h1>
          <p>Swap voicelines, recolor ability effects and test them in the game in a couple of clicks.</p>
          <div className="hero-actions">
            <button className="primary big" onClick={() => openVpk()}>
              {opened ? "Open another VPK…" : "Open a VPK…"}
            </button>
            {opened && (
              <button className="big" onClick={() => go("vfx")}>
                Continue editing {fileName(opened.path)}
              </button>
            )}
            {startTour && (
              <button className="big ghost" onClick={startTour}>
                Take the tour
              </button>
            )}
          </div>
        </div>
        <HeroArt theme={theme} />
      </section>

      <section className="stats">
        <div className="stat">
          <div className="stat-label">
            <span className={"dot" + (opened ? " on" : "")} /> Opened mod
          </div>
          {opened ? (
            <>
              <div className="stat-value" title={opened.path}>
                {fileName(opened.path)}
              </div>
              <div className="stat-sub">
                {fileCount(opened.files)} · {opened.game ? "game files linked" : isGamePak(opened.path) ? "the game's own files" : "no game VPK linked"}
              </div>
            </>
          ) : (
            <>
              <div className="stat-value muted">Nothing open</div>
              <div className="stat-sub">Open a mod's VPK to start editing.</div>
            </>
          )}
        </div>
        <div className="stat">
          <div className="stat-label">
            <span className={"dot" + (card.edits ? " warn" : "")} /> Edits to pack
          </div>
          <div className="stat-value">{card.title}</div>
          <div className="stat-sub">{card.text}</div>
        </div>
        <div className="stat">
          <div className="stat-label">
            <span className={"dot" + (game?.dir ? (game.running ? " warn" : " on") : found?.dir ? " on" : "")} /> Game
          </div>
          <div className="stat-value">{game?.dir ? (game.running ? "Deadlock is running" : "Ready to test") : found?.dir ? "Deadlock found" : "Not found yet"}</div>
          <div className="stat-sub">
            {asking
              ? "Checking…"
              : game?.dir
              ? `${mods(game.paks.length)}${game.enabled ? "" : " · addons not enabled in gameinfo.gi"}`
              : found?.dir
                ? `${mods(found.mods)} · open one to change and test it`
                : "Found once a mod with the game's files is open."}
          </div>
        </div>
      </section>

      <div className="home-cols">
        <section>
          <h2 className="home-h">Tools</h2>
          <div className="tiles">
            {TOOLS.map((t) => (
              <button
                key={t.id}
                className={"tile" + (t.later ? " later" : "")}
                onClick={() => (t.needsVpk && !opened ? openVpk() : go(t.id))}
                title={t.needsVpk && !opened ? "Opens a VPK first" : ""}
              >
                <span className="tile-icon"><t.art size={18} strokeWidth={2} /></span>
                <span className="tile-title">
                  {t.title}
                  {t.later && <span className="tag">soon</span>}
                </span>
                <span className="tile-text">{t.text}</span>
                {!t.later && <ArrowRight className="tile-go" size={16} />}
              </button>
            ))}
          </div>
        </section>

        <section>
          <h2 className="home-h">Recent mods</h2>
          <div className="recent">
            {recent.length === 0 && <p className="muted small recent-empty">Mods you open show up here.</p>}
            {recent.map((r) => (
              <button
                key={r.path}
                className={"recent-row" + (opened?.path === r.path ? " on" : "")}
                onClick={() => (opened?.path === r.path ? go("browser") : openVpk(r.path))}
                title={r.path}
              >
                <span className="recent-name">{fileName(r.path)}{isGamePak(r.path) && " · the game's own"}</span>
                <span className="recent-dir">{shortFolder(r.path)}</span>
                <span className="recent-meta"><Clock size={12} /> {opened?.path === r.path ? "open now" : ago(r.at)}</span>
              </button>
            ))}
          </div>

          <h2 className="home-h">How it works</h2>
          <ol className="steps">
            <li>
              <b>Open</b> your mod's <code>pakNN_dir.vpk</code>, or the game's <code>pak01_dir.vpk</code>.
            </li>
            <li>
              <b>Edit</b> voicelines or effect colors.
            </li>
            <li>
              <b>Test in game</b>: one button packs it into addons and starts Deadlock.
            </li>
          </ol>
        </section>
      </div>
    </div>
  );
}
