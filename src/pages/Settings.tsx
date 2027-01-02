import { useState } from "react";
import { call, showError } from "../lib/call";
import { Heart } from "lucide-react";
import { CacheSettings } from "../components/GameCache";
import logoUrl from "../assets/logo.png";
import { Check } from "lucide-react";
import { forget, GMOD, LAYOUTS, resetSettings, setSettings, THEMES, useSettings, type Settings as S } from "../lib/settings";

function Toggle({ k, title, text }: { k: keyof S; title: string; text: string }) {
  const s = useSettings();
  const on = Boolean(s[k]);
  return (
    <div className="set-row">
      <div className="set-text">
        <b>{title}</b>
        <span>{text}</span>
      </div>
      <button className={"switch" + (on ? " on" : "")} role="switch" aria-checked={on} aria-label={title} onClick={() => setSettings({ [k]: !on } as Partial<S>)} />
    </div>
  );
}

export default function Settings({ startTour }: { startTour: () => void }) {
  const s = useSettings();
  const [notices, setNotices] = useState<string | null>(null);
  const showNotices = () => {
    if (notices != null) return setNotices(null);
    import("../../THIRD-PARTY-NOTICES.txt?raw").then((m) => setNotices(m.default)).catch((e) => showError(e));
  };
  return (
    <div className="settings">
      <div>
        <h1>Settings</h1>
        <p className="muted">Saved on this computer and used every time Deadforge starts.</p>
      </div>

      <section className="set-card">
        <h2>Theme</h2>
        <div className="theme-grid">
          {THEMES.map((t) => (
            <button key={t.id} className={"theme-card" + (s.theme === t.id ? " on" : "")} onClick={() => setSettings({ theme: t.id })}>
              <div className="theme-sw">
                {t.swatch.map((c, i) => (
                  <span key={i} style={{ background: c }} />
                ))}
              </div>
              <div className="theme-name">
                {t.name} {s.theme === t.id && <Check size={13} style={{ verticalAlign: -2 }} />}
              </div>
              <div className="theme-blurb">{t.blurb}</div>
            </button>
          ))}
        </div>
        <Toggle k="effects" title="Theme effects" text="Moving extras: snow, petals, embers, hextech sparks and more, depending on the theme." />
      </section>

      <section className="set-card">
        <h2>Layout</h2>
        {s.theme === GMOD && <p className="muted">The GMod theme has its own menu, bottom bar and square corners. These choices come back with any other theme.</p>}
        <div className="layout-grid">
          {LAYOUTS.map((l) => (
            <button key={l.id} className={"layout-card" + (s.layout === l.id ? " on" : "")} onClick={() => setSettings({ layout: l.id })}>
              <div className={"layout-mini lm-" + l.id} aria-hidden>
                <i className="lm-nav" />
                <i className="lm-body" />
              </div>
              <div className="theme-name">
                {l.name} {s.layout === l.id && <Check size={13} style={{ verticalAlign: -2 }} />}
              </div>
              <div className="theme-blurb">{l.blurb}</div>
            </button>
          ))}
        </div>
        <div className="set-row">
          <div className="set-text">
            <b>Spacing</b>
            <span>Compact fits more rows on screen.</span>
          </div>
          <div className="seg">
            {(["comfortable", "compact"] as const).map((d) => (
              <button key={d} className={s.density === d ? "on" : ""} onClick={() => setSettings({ density: d })}>
                {d === "comfortable" ? "Comfortable" : "Compact"}
              </button>
            ))}
          </div>
        </div>
        <div className="set-row">
          <div className="set-text">
            <b>Corners</b>
            <span>Round and soft, or sharp and squared off.</span>
          </div>
          <div className="seg">
            {(["round", "sharp"] as const).map((c) => (
              <button key={c} className={s.corners === c ? "on" : ""} onClick={() => setSettings({ corners: c })}>
                {c === "round" ? "Round" : "Sharp"}
              </button>
            ))}
          </div>
        </div>
      </section>

      <section className="set-card">
        <h2>Look and feel</h2>
        <div className="set-row">
          <div className="set-text">
            <b>Interface size</b>
            <span>Makes text and buttons bigger or smaller.</span>
          </div>
          <div className="set-scale">
            <input type="range" min={0.85} max={1.25} step={0.05} value={s.scale} onChange={(e) => setSettings({ scale: Number(e.target.value) })} />
            <span className="mono">{Math.round(s.scale * 100)}%</span>
          </div>
        </div>
        <Toggle k="reduceMotion" title="Reduce motion" text="Turns off animations and moving effects." />
      </section>

      <section className="set-card">
        <h2>You</h2>
        <div className="set-row">
          <div className="set-text">
            <b>Your name</b>
            <span>Used in the greeting when Deadforge opens.</span>
          </div>
          <input value={s.userName} maxLength={40} onChange={(e) => setSettings({ userName: e.target.value })} style={{ width: 200 }} />
        </div>
        <Toggle k="welcome" title="Greet me at start" text="Says hello and asks whether to continue the last session or start a new one." />
      </section>

      <section className="set-card">
        <h2>Memory</h2>
        <Toggle k="reopenLast" title="Reopen the last mod" text="When the greeting is off: opens the mod you had open last time." />
        <Toggle k="rememberPage" title="Remember the last page" text="When the greeting is off: starts on the page you were on instead of Home." />
        <div className="set-row">
          <div className="set-text">
            <b>Forget recent mods</b>
            <span>Clears the recent list and the last opened mod.</span>
          </div>
          <button onClick={forget}>Forget</button>
        </div>
      </section>

      <CacheSettings />

      <section className="set-card about-card">
        <img src={logoUrl} alt="" className="about-logo" />
        <div className="set-text">
          <b>Deadforge</b>
          <span>
            Made by <b>ceerel</b>. If it saved you time, you can chip in for a new guitar.
          </span>
          <span>Uses LAME (LGPL) for MP3 encoding.</span>
          <span>Not affiliated with or endorsed by Valve. Deadlock's assets belong to Valve.</span>
        </div>
        <button aria-expanded={notices != null} onClick={showNotices}>
          Licences
        </button>
        <button className="primary" onClick={() => call("open_kofi").catch(() => {})}>
          <Heart size={14} /> Support on Ko-fi
        </button>
      </section>
      {notices != null && <pre className="set-card notices">{notices}</pre>}

      <section className="set-card">
        <h2>Help</h2>
        <div className="set-row">
          <div className="set-text">
            <b>Welcome tutorial</b>
            <span>A short tour of what each page does.</span>
          </div>
          <button onClick={startTour}>Show tutorial</button>
        </div>
        <div className="set-row">
          <div className="set-text">
            <b>Reset settings</b>
            <span>Puts every setting back to how it started.</span>
          </div>
          <button onClick={resetSettings}>Reset</button>
        </div>
      </section>
    </div>
  );
}
