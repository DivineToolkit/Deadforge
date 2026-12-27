import { lazy, Suspense, useEffect, useLayoutEffect, useRef, useState } from "react";
import Browser, { type Opened, type OpenRequest } from "./pages/Browser";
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
import Settings from "./pages/Settings";
import Library from "./pages/Library";
import Tour from "./components/Tour";
import Snow, { THEME_PARTICLES } from "./components/Snow";
import Ritoshark from "./components/Ritoshark";
import Welcome from "./components/Welcome";
import EditBar from "./components/EditBar";
import JobBar from "./components/JobBar";
import AskBox from "./components/AskBox";
import ContextMenu from "./components/ContextMenu";
import SideTools from "./components/SideTools";
import Backdrop from "./components/Backdrop";
import BottomBar from "./components/BottomBar";
import { CacheAsk, CacheStatus } from "./components/GameCache";
import { beginCache, useCache } from "./lib/gameCache";
import { askNow, leaveMod } from "./lib/edits";
import { editCall } from "./lib/editCall";
import { toast } from "./lib/toast";
import { fileCount } from "./components/fileTypes";
import { isGamePak, movedTo } from "./lib/recent";
import { PAGES, pageInfo, type PageId } from "./lib/pages";
import { getSettings, GMOD, memory, remember, setSettings, useSettings } from "./lib/settings";
// three.js is big; only the viewer window and the Effects page need it.
const ViewerWindow = lazy(() => import("./viewer/ViewerWindow"));
const Effects = lazy(() => import("./pages/Effects"));
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { listen } from "@tauri-apps/api/event";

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

const fileName = (p: string) => p.split(/[\\/]/).pop() ?? p;

export default function App() {
  if (VIEWER)
    return (
      <Suspense fallback={<p className="muted">Loading viewer…</p>}>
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
  const go = (id: PageId) => {
    setPage(id);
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
    return () => {
      window.removeEventListener("resize", place);
      ro?.disconnect();
    };
  }, [page, gmod]);

  const toCache = () => {
    go("settings");
    setTimeout(() => document.getElementById("game-cache")?.scrollIntoView({ behavior: "smooth", block: "center" }), 100);
  };

  return (
    <div className="shell">
      {gmod ? (
        <Backdrop menu={page === "home"} />
      ) : (
        <nav className="sidebar" ref={navRef}>
          {pill && <div className="nav-pill" style={{ top: pill.top, height: pill.height }} />}
          <div className="brand">
            <img className="logo" src={logoUrl} alt="" />
            <span>
              Deadforge
            </span>
          </div>
          {PAGES.map((p) => (
            <button
              key={p.id}
              data-tour={p.id}
              className={"nav" + (p.id === page ? " active" : "")}
              onClick={() => go(p.id)}
              title={p.needsVpk && !opened ? "Open a VPK first" : p.hint}
            >
              <p.icon className="nav-icon" size={16} strokeWidth={2} />
              <span className="nav-label">{p.label}</span>
              <span className="nav-hint">{p.hint}</span>
            </button>
          ))}
          <SideTools opened={opened} epoch={epoch} openVpk={openHere} />
          <CacheStatus onClick={toCache} />
          <div className="side-foot" data-tour="opened">
            <div className="side-foot-title">
              <span className={"dot" + (opened ? " on" : "")} />
              Opened mod
            </div>
            {opened ? (
              <>
                <div className="side-foot-name" title={opened.path}>
                  {fileName(opened.path)}
                </div>
                <div className="muted small">
                  {fileCount(opened.files)}
                  {opened.game ? " · game linked" : isGamePak(opened.path) ? " · the game's own" : " · no game VPK"}
                </div>
              </>
            ) : (
              <div className="muted small">None yet.</div>
            )}
          </div>
        </nav>
      )}
      <main className={"content" + (gmod && page !== "home" ? " paged" : "")}>
        <EditBar epoch={epoch} opened={opened != null} />
        {/* Pages stay mounted so switching tabs keeps their state. */}
        <div className="page" hidden={page !== "home"}>
          {gmod ? (
            <MainMenu active={page === "home"} opened={opened} epoch={epoch} go={go} startTour={tour} quit={() => void quit()} openVpk={openHere} />
          ) : (
            <Home active={page === "home"} opened={opened} epoch={epoch} go={go} startTour={tour} openVpk={openHere} />
          )}
        </div>
        <div className="page" hidden={page !== "browser"}>
          <Browser
            request={openReq}
            onChanged={(o) => {
              setOpened(o);
              remember({ lastVpk: o.path });
              setEpoch((n) => n + 1);
            }}
            onMoved={(path) => {
              setOpened((o) => movedTo(o, path));
              remember({ lastVpk: path });
            }}
          />
        </div>
        {show("voicelines") && (
          <div className="page" hidden={page !== "voicelines"}>
            <Voicelines active={page === "voicelines"} epoch={epoch} />
          </div>
        )}
        {show("vfx") && (
          <div className="page" hidden={page !== "vfx"}>
            <VfxRecolor active={page === "vfx"} epoch={epoch} />
          </div>
        )}
        {visited.has("effects") && (
          <div className="page" hidden={page !== "effects"}>
            <Suspense fallback={<p className="muted">Loading…</p>}>
              <Effects active={page === "effects"} epoch={epoch} />
            </Suspense>
          </div>
        )}
        {show("anims") && (
          <div className="page" hidden={page !== "anims"}>
            <Animations active={page === "anims"} epoch={epoch} />
          </div>
        )}
        {show("images") && (
          <div className="page" hidden={page !== "images"}>
            <Images modName={opened ? fileName(opened.path) : ""} active={page === "images"} epoch={epoch} />
          </div>
        )}
        {show("select") && (
          <div className="page" hidden={page !== "select"}>
            <HeroSelect active={page === "select"} epoch={epoch} />
          </div>
        )}
        {show("physics") && (
          <div className="page" hidden={page !== "physics"}>
            <Physics active={page === "physics"} epoch={epoch} />
          </div>
        )}
        {visited.has("extract") && (
          <div className="page" hidden={page !== "extract"}>
            <Extractor active={page === "extract"} />
          </div>
        )}
        {current.needsVpk && !opened && (
          <div className="empty-page">
            <div className="empty-card">
              <h1>{current.label}</h1>
              <p>{current.hint}. First open the mod you want to change.</p>
              <button className="primary" onClick={() => openHere()}>
                Open VPK…
              </button>
            </div>
          </div>
        )}
        {visited.has("mods") && (
          <div className="page" hidden={page !== "mods"}>
            <Library
              active={page === "mods"}
              openVpk={(path) => {
                go("browser");
                setOpenReq((r) => ({ n: r.n + 1, path }));
              }}
            />
          </div>
        )}
        {page === "settings" && (
          <div className="page scrolls">
            <Settings startTour={tour} />
          </div>
        )}
        <JobBar />
      </main>
      {gmod && <BottomBar page={page} go={go} opened={opened} epoch={epoch} openVpk={openHere} toCache={toCache} />}
      {asking && <CacheAsk />}
      {touring && !asking && <Tour onDone={endTour} />}
      {welcoming && <Welcome onContinue={() => closeWelcome(true)} onNew={() => closeWelcome(false)} />}
      {THEME_PARTICLES[settings.theme] && settings.effects && !settings.reduceMotion && <Snow kind={THEME_PARTICLES[settings.theme]} />}
      <Ritoshark />
      <ContextMenu />
      <AskBox />
    </div>
  );
}
