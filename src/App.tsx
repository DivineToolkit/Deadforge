import { Loader2 } from "lucide-react";
import { Fragment, lazy, Suspense, useEffect, useLayoutEffect, useRef, useState } from "react";
import Browser, { recentVpks, type Opened, type OpenRequest } from "./pages/Browser";
import Home from "./pages/Home";
import MainMenu from "./pages/MainMenu";
import logoUrl from "./assets/logo.png";
import Voicelines from "./pages/Voicelines";
import VfxRecolor from "./pages/VfxRecolor";
import Animations from "./pages/Animations";
import Images from "./pages/Images";
import HeroSelect from "./pages/HeroSelect";
import Physics from "./pages/Physics";
import Extractor from "./pages/Extractor";
import Settings, { type SettingsTab } from "./pages/Settings";
import Library from "./pages/Library";
import Tour from "./components/Tour";
import Safe from "./components/Safe";
import { OnPage } from "./lib/onPage";
import Snow, { THEME_PARTICLES } from "./components/Snow";
import Ritoshark from "./components/Ritoshark";
import Welcome from "./components/Welcome";
import TopBar from "./components/TopBar";
import JobBar from "./components/JobBar";
import AskBox, { Unasked } from "./components/AskBox";
import ModDrop from "./components/ModDrop";
import FrameDialog from "./components/FrameDialog";
import ContextMenu from "./components/ContextMenu";
import OpenedBefore from "./components/OpenedBefore";
import SideTools from "./components/SideTools";
import Backdrop from "./components/Backdrop";
import BottomBar from "./components/BottomBar";
import { CacheAsk, CacheStatus } from "./components/GameCache";
import { beginCache, useCache } from "./lib/gameCache";
import { askNow, leaveMod, notifyMod } from "./lib/edits";
import { editCall } from "./lib/editCall";
import { toast } from "./lib/toast";
import { movedTo } from "./lib/recent";
import { PAGES, pageInfo, type PageId } from "./lib/pages";
import { getSettings, GMOD, memory, remember, setSettings, useSettings } from "./lib/settings";
// three.js is big; only the viewer window and the Effects page need it.
const ViewerWindow = lazy(() => import("./viewer/ViewerWindow"));
const Effects = lazy(() => import("./pages/Effects"));
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { listen } from "./lib/listen";

/** The model viewer lives in its own window, labelled "viewer" by the backend. */
function isViewerWindow() {
  try {
    if (new URLSearchParams(location.search).get("view") === "viewer") return true; // for tests
    return getCurrentWebviewWindow().label === "viewer";
  } catch {
    return false;
  }
}
const VIEWER = isViewerWindow();

/** In the middle of a page whose code is still loading. */
const Opening = ({ what }: { what: string }) => (
  <div className="opening-page muted" role="status">
    <Loader2 size={22} className="spin" />
    {what}
  </div>
);
const fileName = (p: string) => p.split(/[\\/]/).pop() ?? p;

export default function App() {
  if (VIEWER)
    return (
      <Suspense fallback={<Opening what="Opening the model viewer…" />}>
        <ViewerWindow />
      </Suspense>
    );
  return <MainApp />;
}

const startPage = (): PageId => {
  const p = memory().page as PageId | undefined;
  // Pages that need a mod wait for it to reopen; Home or Browser are safe to start on.
  return p && PAGES.some((x) => x.id === p) ? p : "home";
};

function MainApp() {
  const settings = useSettings();
  // The GMod theme has a main menu and a bottom bar in place of the sidebar.
  const gmod = settings.theme === GMOD;
  // The opening screen (greeting, continue or new session); always on the first launch.
  const [welcoming, setWelcoming] = useState(() => settings.welcome || (!settings.userName && !settings.nameSkipped));
  const [page, setPage] = useState<PageId>(() => (!welcoming && settings.rememberPage ? startPage() : "home"));
  const [touring, setTouring] = useState(false);
  const cache = useCache();
  // Asked once, after the greeting and before the tour; only when the game is on this computer.
  const asking = !welcoming && !!cache && cache.game && cache.mode === null;
  useEffect(() => void beginCache().catch(console.error), []);
  const [openReq, setOpenReq] = useState<OpenRequest>({ n: 0 });
  // Bumped whenever the opened VPK or its game layer changes, so pages reload.
  const [epoch, setEpoch] = useState(0);
  const [opened, setOpened] = useState<Opened | null>(null);
  const [visited, setVisited] = useState<Set<PageId>>(new Set(["home", "browser"]));
  const current = pageInfo(page);
  /** The page of Settings that something else than its own menu leads to. */
  const [settingsAt, setSettingsAt] = useState<{ tab: SettingsTab; n: number }>();
  const go = (id: PageId) => {
    setPage(id);
    setSettingsAt(undefined);
    remember({ page: id });
    setVisited((v) => (v.has(id) ? v : new Set(v).add(id)));
  };
  const resume = (reopen: boolean, toPage: boolean) => {
    const last = memory().lastVpk;
    if (reopen && last) setOpenReq((r) => ({ n: r.n + 1, path: last }));
    if (toPage) go(startPage());
  };
  // Without the opening screen, the settings decide what comes back.
  useEffect(() => {
    if (welcoming) return;
    resume(settings.reopenLast, settings.rememberPage);
    if (!settings.tutorialDone) tour();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  const closeWelcome = (cont: boolean) => {
    setWelcoming(false);
    if (cont) resume(true, true);
    else go("home");
    if (!getSettings().tutorialDone) tour();
  };
  /** In the GMod theme the tour points at the lines of the main menu. */
  const tour = () => {
    if (gmod) go("home");
    setTouring(true);
  };
  const endTour = () => {
    setTouring(false);
    setSettings({ tutorialDone: true });
  };
  /** Open a VPK without leaving the page (Home and Browser show the browser). */
  const openHere = (path?: string) => {
    if (page === "home") go("browser");
    setOpenReq((r) => ({ n: r.n + 1, path }));
  };
  const openRef = useRef(openHere);
  openRef.current = openHere;
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && !e.altKey && !e.shiftKey && e.key.toLowerCase() === "o") {
        e.preventDefault();
        setWelcoming(false);
        openRef.current();
      }
    };
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  }, []);
  // Quit, from the menu or by closing the window: unsaved changes are asked about first.
  const leaving = useRef(false);
  const quit = async () => {
    // Still waiting for a change: ask about it now.
    if (leaving.current) return askNow();
    leaving.current = true;
    try {
      if ((await leaveMod("close")) !== "stay") await editCall("quit");
    } catch (e) {
      toast(String(e));
    } finally {
      leaving.current = false;
    }
  };
  const quitRef = useRef(quit);
  quitRef.current = quit;
  useEffect(() => {
    const un = listen("close-asked", () => void quitRef.current());
    return () => void un.then((f) => f());
  }, []);
  // Pages that edit a mod are only built once a VPK is open (they cost nothing until then).
  const show = (id: PageId) => visited.has(id) && opened != null;

  // The highlight behind the active page glides between sidebar items.
  const navRef = useRef<HTMLElement>(null);
  const [pill, setPill] = useState<{ top: number; height: number } | null>(null);
  useLayoutEffect(() => {
    const place = () => {
      const el = navRef.current?.querySelector<HTMLElement>(".nav.active");
      if (el) setPill({ top: el.offsetTop, height: el.offsetHeight });
    };
    place();
    window.addEventListener("resize", place);
    const ro = navRef.current ? new ResizeObserver(place) : null;
    if (navRef.current) ro?.observe(navRef.current);
    const row = navRef.current?.querySelector(".nav");
    if (row) ro?.observe(row, { box: "border-box" }); // rows get lower while the preload is shown
    return () => {
      window.removeEventListener("resize", place);
      ro?.disconnect();
    };
  }, [page, gmod]);

  const toCache = () => {
    go("settings");
    setSettingsAt((a) => ({ tab: "cache", n: (a?.n ?? 0) + 1 }));
  };

  return (
    <div className="shell">
      {gmod ? (
        <Safe float line="The pictures behind the menu stopped working. Everything else still works.">
          <Backdrop menu={page === "home"} />
        </Safe>
      ) : (
        <nav className="sidebar" ref={navRef}>
          {pill && <div className="nav-pill" style={{ top: pill.top, height: pill.height }} />}
          <div className="brand">
            <img className="logo" src={logoUrl} alt="" />
            <span>
              Deadforge
            </span>
          </div>
          {PAGES.map((p, i) => (
            <Fragment key={p.id}>
              {p.group && p.group !== PAGES[i - 1]?.group && <div className="nav-group">{p.group}</div>}
              <button
                data-tour={p.id}
                className={"nav" + (p.id === page ? " active" : "") + (p.id === "settings" ? " nav-last" : "") + (p.needsVpk && !opened ? " later" : "")}
                aria-current={p.id === page ? "page" : undefined}
                onClick={() => go(p.id)}
                title={`${p.label}: ${p.hint[0].toLowerCase()}${p.hint.slice(1)}${p.needsVpk && !opened ? ". Open a mod first" : ""}`}
              >
                <p.icon className="nav-icon" size={16} strokeWidth={2} />
                <span className="nav-label">{p.label}</span>
              </button>
            </Fragment>
          ))}
          <Safe line="The links in this bar stopped working.">
            <SideTools />
          </Safe>
          <Safe line="The loading status stopped working. Loading goes on; Settings shows it too.">
            <CacheStatus onClick={toCache} />
          </Safe>
        </nav>
      )}
      <main className={"content" + (gmod && page !== "home" ? " paged" : "")}>
        {/* Save, Ctrl+S and the short messages go with it. Closing still asks, from the window itself. */}
        <Safe line="The bar with Save and Undo stopped working. Press Reopen, or close Deadforge and choose Save when it asks: only saved changes come back.">
          <TopBar opened={opened} epoch={epoch} openVpk={openHere} plain={gmod && page === "home"} />
        </Safe>
        {/* Pages stay mounted so switching tabs keeps their state. */}
        <div className="page" hidden={page !== "home"}>
          <Safe>
            {gmod ? (
              <MainMenu active={page === "home"} opened={opened} epoch={epoch} go={go} startTour={tour} quit={() => void quit()} openVpk={openHere} />
            ) : (
              <Home active={page === "home"} opened={opened} epoch={epoch} go={go} openVpk={openHere} />
            )}
          </Safe>
        </div>
        <div className="page" hidden={page !== "browser"}>
          <Safe onReopen={() => setOpenReq({ n: 0 })}>
            <OnPage.Provider value={page === "browser"}>
              <Browser
                mod={opened?.path}
                request={openReq}
                onChanged={(o) => {
                  notifyMod();
                  setOpened(o);
                  remember({ lastVpk: o.path });
                  setEpoch((n) => n + 1);
                }}
                onCounted={(files, path) => setOpened((o) => (o && o.path === path && o.files !== files ? { ...o, files } : o))}
                onMoved={(path) => {
                  setOpened((o) => movedTo(o, path));
                  remember({ lastVpk: path });
                }}
              />
            </OnPage.Provider>
          </Safe>
        </div>
        {show("voicelines") && (
          <div className="page" hidden={page !== "voicelines"}>
            <Safe>
              <OnPage.Provider value={page === "voicelines"}>
                <Voicelines active={page === "voicelines"} epoch={epoch} />
              </OnPage.Provider>
            </Safe>
          </div>
        )}
        {show("vfx") && (
          <div className="page" hidden={page !== "vfx"}>
            <Safe>
              <OnPage.Provider value={page === "vfx"}>
                <VfxRecolor active={page === "vfx"} epoch={epoch} />
              </OnPage.Provider>
            </Safe>
          </div>
        )}
        {visited.has("effects") && (
          <div className="page" hidden={page !== "effects"}>
            <Safe>
              <Suspense fallback={<Opening what="Opening the effects…" />}>
                <Effects active={page === "effects"} epoch={epoch} />
              </Suspense>
            </Safe>
          </div>
        )}
        {show("anims") && (
          <div className="page" hidden={page !== "anims"}>
            <Safe>
              <OnPage.Provider value={page === "anims"}>
                <Animations active={page === "anims"} epoch={epoch} />
              </OnPage.Provider>
            </Safe>
          </div>
        )}
        {show("images") && (
          <div className="page" hidden={page !== "images"}>
            <Safe>
              <OnPage.Provider value={page === "images"}>
                <Images modName={opened ? fileName(opened.path) : ""} active={page === "images"} epoch={epoch} />
              </OnPage.Provider>
            </Safe>
          </div>
        )}
        {show("select") && (
          <div className="page" hidden={page !== "select"}>
            <Safe>
              <OnPage.Provider value={page === "select"}>
                <HeroSelect active={page === "select"} epoch={epoch} />
              </OnPage.Provider>
            </Safe>
          </div>
        )}
        {show("physics") && (
          <div className="page" hidden={page !== "physics"}>
            <Safe>
              <Physics active={page === "physics"} epoch={epoch} />
            </Safe>
          </div>
        )}
        {visited.has("extract") && (
          <div className="page" hidden={page !== "extract"}>
            <Safe>
              <Extractor active={page === "extract"} />
            </Safe>
          </div>
        )}
        {current.needsVpk && !opened && (
          <div className="empty-page">
            <div className="empty-card">
              <current.icon size={38} strokeWidth={1.6} />
              <h1>{current.label}</h1>
              <p>{current.hint}. Open the mod you want to change first.</p>
              <button className="primary big" onClick={() => openHere()}>
                Open a mod…
              </button>
              <OpenedBefore recent={recentVpks().slice(0, 5)} open={openHere} />
            </div>
          </div>
        )}
        {visited.has("mods") && (
          <div className="page" hidden={page !== "mods"}>
            <Safe>
              <Library
                active={page === "mods"}
                openVpk={(path) => {
                  go("browser");
                  setOpenReq((r) => ({ n: r.n + 1, path }));
                }}
              />
            </Safe>
          </div>
        )}
        {page === "settings" && (
          <div className="page">
            <Safe>
              <Settings startTour={tour} at={settingsAt} />
            </Safe>
          </div>
        )}
        <Safe line="The list of running work stopped working. The work goes on, but you can't see or cancel it here.">
          <JobBar />
        </Safe>
      </main>
      {gmod && (
        <Safe float line="The bar at the bottom stopped working. Ctrl+O still opens a mod.">
          <BottomBar page={page} go={go} opened={opened} toCache={toCache} />
        </Safe>
      )}
      {asking && (
        <Safe float line="The question about loading game files stopped working. You can answer it in Settings.">
          <CacheAsk />
        </Safe>
      )}
      {touring && !asking && (
        <Safe float line="The tour stopped working. You can use Deadforge as usual.">
          <Tour onDone={endTour} />
        </Safe>
      )}
      {welcoming && (
        <Safe float line="The start screen stopped working. You can use Deadforge as usual: Ctrl+O opens a mod.">
          <Welcome onContinue={() => closeWelcome(true)} onNew={() => closeWelcome(false)} />
        </Safe>
      )}
      {THEME_PARTICLES[settings.theme] && settings.effects && !settings.reduceMotion && <Snow kind={THEME_PARTICLES[settings.theme]} />}
      <Ritoshark />
      <Safe float line="The right-click menu stopped working. The buttons on the pages still work.">
        <ContextMenu />
      </Safe>
      <Safe float line="A question could not be shown, so it was closed and nothing was done. Press Reopen and try again." instead={<Unasked />}>
        <AskBox />
      </Safe>
      <Safe float line="The window to fit a picture stopped working. Press Reopen and try again.">
        <FrameDialog />
      </Safe>
      <ModDrop onDrop={() => go("mods")} />
    </div>
  );
}
