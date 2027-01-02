import { useEffect, useState, type ReactNode } from "react";
import { Check, Heart, Info, LogIn, Minus, Palette, Plus, Zap, type LucideIcon } from "lucide-react";
import { call, showError } from "../lib/call";
import { ask } from "../lib/ask";
import { toast } from "../lib/toast";
import { CacheSettings } from "../components/GameCache";
import SetRow from "../components/SetRow";
import logoUrl from "../assets/logo.png";
import { forget, GMOD, LAYOUTS, resetSettings, setSettings, THEMES, useSettings, type Settings as S } from "../lib/settings";
import "./settings.css";

export type SettingsTab = "look" | "start" | "cache" | "about";
const TABS: { id: SettingsTab; label: string; icon: LucideIcon }[] = [
  { id: "look", label: "Look", icon: Palette },
  { id: "start", label: "Starting up", icon: LogIn },
  { id: "cache", label: "Preloading", icon: Zap },
  { id: "about", label: "Help and about", icon: Info },
];

function Toggle({ k, title, text }: { k: keyof S; title: string; text?: string }) {
  const on = Boolean(useSettings()[k]);
  return (
    <SetRow title={title} text={text}>
      <button className={"switch" + (on ? " on" : "")} role="switch" aria-checked={on} aria-label={title} onClick={() => setSettings({ [k]: !on } as Partial<S>)} />
    </SetRow>
  );
}

function Pick<K extends "density" | "corners">({ k, title, text, of }: { k: K; title: string; text: string; of: [value: string, label: string][] }) {
  const s = useSettings();
  return (
    <SetRow title={title} text={text}>
      <div className="seg" role="group" aria-label={title}>
        {of.map(([v, label]) => (
          <button key={v} className={s[k] === v ? "on" : ""} aria-pressed={s[k] === v} onClick={() => setSettings({ [k]: v } as Partial<S>)}>
            {label}
          </button>
        ))}
      </div>
    </SetRow>
  );
}

const SIZES = [0.85, 1.25];
function Size() {
  const { scale } = useSettings();
  const by = (d: number) => setSettings({ scale: Math.min(SIZES[1], Math.max(SIZES[0], Math.round((scale + d) * 100) / 100)) });
  return (
    <SetRow title="Size" text="Makes text and buttons bigger or smaller.">
      <div className="st-size" role="group" aria-label="Size of the app">
        <button className="icon-btn" aria-label="Smaller" title="Smaller" disabled={scale <= SIZES[0]} onClick={() => by(-0.05)}>
          <Minus size={16} />
        </button>
        <button className="st-now" title="Back to 100%" onClick={() => setSettings({ scale: 1 })}>
          {Math.round(scale * 100)}%
        </button>
        <button className="icon-btn" aria-label="Bigger" title="Bigger" disabled={scale >= SIZES[1]} onClick={() => by(0.05)}>
          <Plus size={16} />
        </button>
      </div>
    </SetRow>
  );
}

function Look() {
  const s = useSettings();
  const gmod = s.theme === GMOD;
  return (
    <>
      <h2>Theme</h2>
      <div className="st-themes" role="radiogroup" aria-label="Theme">
        {THEMES.map((t) => (
          <button key={t.id} role="radio" aria-checked={s.theme === t.id} className={"st-theme" + (s.theme === t.id ? " on" : "")} title={t.blurb} onClick={() => setSettings({ theme: t.id })}>
            <span className="st-sw" style={{ background: t.swatch[0] }} aria-hidden>
              <i style={{ background: t.swatch[1] }} />
              <i style={{ background: t.swatch[2] }} />
            </span>
            {t.name}
            {s.theme === t.id && <Check size={14} />}
          </button>
        ))}
      </div>
      {!gmod && (
        <>
          <h2>Menu</h2>
          <div className="st-layouts" role="radiogroup" aria-label="Menu">
            {LAYOUTS.map((l) => (
              <button key={l.id} role="radio" aria-checked={s.layout === l.id} className={"st-layout" + (s.layout === l.id ? " on" : "")} title={l.blurb} onClick={() => setSettings({ layout: l.id })}>
                <span className={"layout-mini lm-" + l.id} aria-hidden>
                  <i className="lm-nav" />
                  <i className="lm-body" />
                </span>
                {l.name}
              </button>
            ))}
          </div>
        </>
      )}
      <h2>Details</h2>
      <Size />
      <Pick k="density" title="Spacing" text="Compact fits more on the screen." of={[["comfortable", "Comfortable"], ["compact", "Compact"]]} />
      {!gmod && <Pick k="corners" title="Corners" text="Round and soft, or square." of={[["round", "Round"], ["sharp", "Sharp"]]} />}
      <Toggle k="effects" title="Theme effects" text="Snow, petals, embers and other moving extras of a theme." />
      <Toggle k="reduceMotion" title="Reduce motion" text="Turns off animations and moving effects." />
    </>
  );
}

function Start() {
  const s = useSettings();
  return (
    <>
      <SetRow title="Your name" text="Used to greet you.">
        <input value={s.userName} maxLength={40} aria-label="Your name" placeholder="No name" onChange={(e) => setSettings({ userName: e.target.value })} />
      </SetRow>
      <Toggle k="welcome" title="Ask what to do at start" text="Says hello, and asks whether to go on with the last mod or start fresh." />
      {!s.welcome && (
        <>
          <Toggle k="reopenLast" title="Open the last mod again" text="The mod you had open when Deadforge closed." />
          <Toggle k="rememberPage" title="Start on the last page" text="Instead of Home." />
        </>
      )}
      <SetRow title="Mods you opened before" text="The list on Home and in the menu of the open mod.">
        <button onClick={() => (forget(), toast("The list is empty now"))}>Forget them</button>
      </SetRow>
    </>
  );
}

function About({ startTour }: { startTour: () => void }) {
  const [notices, setNotices] = useState<string | null>(null);
  const showNotices = () => {
    if (notices != null) return setNotices(null);
    import("../../THIRD-PARTY-NOTICES.txt?raw").then((m) => setNotices(m.default)).catch((e) => showError(e));
  };
  const reset = async () => {
    const yes = await ask({ title: "Put every setting back?", text: "Theme, sizes and start-up go back to how they were at first. Your name, your mods and the preloaded files stay.", choices: [{ id: "yes", label: "Put them back", primary: true }, { id: "no", label: "Cancel" }] });
    if (yes === "yes") resetSettings();
  };
  return (
    <>
      <div className="st-about">
        <img src={logoUrl} alt="" />
        <div>
          <b>Deadforge</b>
          <p>Made by ceerel. If it saved you time, you can chip in for a new guitar.</p>
        </div>
        <button className="primary" onClick={() => call("open_kofi").catch(() => {})}>
          <Heart size={15} /> Support
        </button>
      </div>
      <SetRow title="Tour" text="A short look at what each page does.">
        <button onClick={startTour}>Show me around</button>
      </SetRow>
      <SetRow title="Settings" text="Put every setting back to how it started.">
        <button onClick={() => void reset()}>Reset…</button>
      </SetRow>
      <SetRow title="Licences" text="The open-source parts Deadforge uses, such as LAME (LGPL) for MP3.">
        <button aria-expanded={notices != null} onClick={showNotices}>
          {notices != null ? "Hide" : "Show"}
        </button>
      </SetRow>
      {notices != null && <pre className="st-notices">{notices}</pre>}
      <p className="st-legal">Not affiliated with or endorsed by Valve. Deadlock's assets belong to Valve.</p>
    </>
  );
}

/** `at`: the tab another place asked for. */
export default function Settings({ startTour, at }: { startTour: () => void; at?: { tab: SettingsTab; n: number } }) {
  const [tab, setTab] = useState<SettingsTab>(at?.tab ?? "look");
  useEffect(() => {
    if (at) setTab(at.tab);
  }, [at]);
  const page: Record<SettingsTab, () => ReactNode> = { look: () => <Look />, start: () => <Start />, cache: () => <CacheSettings />, about: () => <About startTour={startTour} /> };
  return (
    <div className="st">
      <nav aria-label="Settings">
        <h1>Settings</h1>
        {TABS.map((t) => (
          <button key={t.id} className={tab === t.id ? "on" : ""} aria-current={tab === t.id ? "page" : undefined} onClick={() => setTab(t.id)}>
            <t.icon size={16} /> {t.label}
          </button>
        ))}
      </nav>
      <div className="st-body" key={tab}>
        {page[tab]()}
      </div>
    </div>
  );
}
