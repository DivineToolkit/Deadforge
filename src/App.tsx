import { lazy, Suspense, useEffect, useLayoutEffect, useRef, useState } from "react";
import { AudioLines, Clapperboard, FolderOpen, House, IdCard, Image as ImageIcon, LayoutGrid, PackageOpen, Palette, Settings as SettingsIcon, Sparkles, Wind, type LucideIcon } from "lucide-react";
import Browser, { type Opened, type OpenRequest } from "./pages/Browser";
import Home from "./pages/Home";
import logoUrl from "./assets/logo.png";
import Voicelines from "./pages/Voicelines";
import Placeholder from "./pages/Placeholder";
import VfxRecolor from "./pages/VfxRecolor";
import Animations from "./pages/Animations";
import Images from "./pages/Images";
import HeroSelect from "./pages/HeroSelect";
import Physics from "./pages/Physics";
import Extractor from "./pages/Extractor";
import Settings from "./pages/Settings";
import Library from "./pages/Library";
import Tour from "./components/Tour";
import Safe from "./components/Safe";
import { OnPage } from "./lib/onPage";
import Snow, { THEME_PARTICLES } from "./components/Snow";
import Ritoshark from "./components/Ritoshark";
import Welcome from "./components/Welcome";
import EditBar from "./components/EditBar";
import JobBar from "./components/JobBar";
import AskBox, { Unasked } from "./components/AskBox";
import ContextMenu from "./components/ContextMenu";
import SideTools from "./components/SideTools";
import { CacheAsk, CacheStatus } from "./components/GameCache";
import { beginCache, useCache } from "./lib/gameCache";
import { askNow, leaveMod, notifyMod } from "./lib/edits";
import { editCall } from "./lib/editCall";
import { toast } from "./lib/toast";
import { fileCount } from "./components/fileTypes";
import { isGamePak, movedTo } from "./lib/recent";
import { getSettings, memory, remember, setSettings, useSettings } from "./lib/settings";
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

type PageId = "home" | "browser" | "voicelines" | "vfx" | "effects" | "anims" | "images" | "select" | "physics" | "extract" | "mods" | "settings";

const PAGES: { id: PageId; label: string; hint: string; needsVpk: boolean; ready: boolean; blurb?: string }[] = [
  { id: "home", label: "Home", hint: "Start here", needsVpk: false, ready: true },
  { id: "browser", label: "VPK Browser", hint: "Open a mod, look at its files", needsVpk: false, ready: true },
  { id: "voicelines", label: "Voicelines", hint: "Listen, replace or mute lines", needsVpk: true, ready: true },
  { id: "vfx", label: "Recolor", hint: "Change ability effect colors", needsVpk: true, ready: true },
  { id: "effects", label: "Effects", hint: "Watch a game effect and see its parts", needsVpk: false, ready: true },
  { id: "anims", label: "Animations", hint: "See and swap what plays when", needsVpk: true, ready: true },
  { id: "images", label: "Icons & HUD", hint: "Change hero icons, HUD and item images", needsVpk: true, ready: true },
  { id: "select", label: "Hero select", hint: "Change a hero's title, name and art on the select screen", needsVpk: true, ready: true },
  { id: "physics", label: "Physics", hint: "Tune hair and cloth physics with a live preview", needsVpk: true, ready: true },
  { id: "extract", label: "Extractor", hint: "Get game models out for Blender", needsVpk: false, ready: true },
  { id: "mods", label: "Mod Library", hint: "Name, thumbnail and credit your mods", needsVpk: false, ready: true },
  { id: "settings", label: "Settings", hint: "Themes, size, memory", needsVpk: false, ready: true },
];

/** Sidebar icons (lucide). */
const ICONS: Record<PageId, LucideIcon> = {
  home: House,
  browser: FolderOpen,
  voicelines: AudioLines,
  vfx: Palette,
  effects: Sparkles,
  anims: Clapperboard,
  images: ImageIcon,
  select: IdCard,
  physics: Wind,
  extract: PackageOpen,
  mods: LayoutGrid,
  settings: SettingsIcon,
};
const Icon = ({ id }: { id: PageId }) => {
  const C = ICONS[id];
  return <C className="nav-icon" size={16} strokeWidth={2} />;
};

const fileName = (p: string) => p.split(/[\\/]/).pop() ?? p;

export default function App() {
  if (VIEWER)
    return (
      <Suspense fallback={<p className="muted">Opening the model viewer: loading the 3D parts of the app…</p>}>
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
  const current = PAGES.find((p) => p.id === page)!;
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
    if (!settings.tutorialDone) setTouring(true);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  const closeWelcome = (cont: boolean) => {
    setWelcoming(false);
    if (cont) resume(true, true);
    else go("home");
    if (!getSettings().tutorialDone) setTouring(true);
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
  // The window was asked to close while there are unsaved changes.
  useEffect(() => {
    let asking = false;
    const un = listen("close-asked", async () => {
      // Still waiting for a change: ask about it now.
      if (asking) return askNow();
      asking = true;
      try {
        if ((await leaveMod("close")) !== "stay") await editCall("quit");
      } catch (e) {
        toast(String(e));
      } finally {
        asking = false;
      }
    });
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
  }, [page]);

  return (
    <div className="shell">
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
            className={"nav" + (p.id === page ? " active" : "") + (!p.ready ? " later" : "")}
            onClick={() => go(p.id)}
            title={p.needsVpk && !opened ? "Open a VPK first" : p.hint}
          >
            <Icon id={p.id} />
            <span className="nav-label">{p.label}</span>
            <span className="nav-hint">{p.hint}</span>
          </button>
        ))}
        <Safe line="The tools in this bar stopped working. Ctrl+O still opens a mod.">
          <SideTools opened={opened} epoch={epoch} openVpk={openHere} />
        </Safe>
        <Safe line="The loading status stopped working. Loading goes on; Settings shows it too.">
          <CacheStatus
            onClick={() => {
              go("settings");
              setTimeout(() => document.getElementById("game-cache")?.scrollIntoView({ behavior: "smooth", block: "center" }), 100);
            }}
          />
        </Safe>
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
      <main className="content">
        {/* Save, Ctrl+S and the short messages go with it. Closing still asks, from the window itself. */}
        <Safe line="The Save and Undo bar stopped working. Press Reopen, or close Deadforge and choose Save when it asks: only saved changes come back.">
          <EditBar epoch={epoch} opened={opened != null} />
        </Safe>
        {/* Pages stay mounted so switching tabs keeps their state. */}
        <div className="page" hidden={page !== "home"}>
          <Safe>
            <Home
              active={page === "home"}
              opened={opened}
              epoch={epoch}
              go={go}
              startTour={() => setTouring(true)}
              openVpk={(path) => {
                go("browser");
                setOpenReq((r) => ({ n: r.n + 1, path }));
              }}
            />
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
              <Suspense fallback={<p className="muted">Opening the Effects page: loading the 3D preview. This takes a moment the first time…</p>}>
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
          <div className="page scrolls">
            <Safe>
              <Settings startTour={() => setTouring(true)} />
            </Safe>
          </div>
        )}
        {!current.ready && <Placeholder title={current.label} blurb={current.blurb ?? ""} />}
        <Safe line="The list of running work stopped working. The work goes on, but you can't see or cancel it here.">
          <JobBar />
        </Safe>
      </main>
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
    </div>
  );
}
