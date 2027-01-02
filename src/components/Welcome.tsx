import { useState } from "react";
import { ArrowRight, History, Sparkles } from "lucide-react";
import logoUrl from "../assets/logo.png";
import { useModLabels } from "../lib/modLabel";
import { memory, setSettings, useSettings } from "../lib/settings";

const PAGE_NAMES: Record<string, string> = {
  home: "Home",
  browser: "VPK Browser",
  voicelines: "Voicelines",
  vfx: "Recolor",
  anims: "Animations",
  images: "Icons & HUD",
  select: "Hero select",
  physics: "Physics",
  extract: "Extractor",
  mods: "Mod Library",
  settings: "Settings",
};

function greeting(d = new Date()) {
  const h = d.getHours();
  if (h >= 5 && h < 12) return "Good morning";
  if (h >= 12 && h < 18) return "Good afternoon";
  return "Good evening";
}

/**
 * The opening screen: asks for a name on first launch, then greets and offers to pick up the
 * last session or start fresh.
 */
export default function Welcome({ onContinue, onNew }: { onContinue: () => void; onNew: () => void }) {
  const s = useSettings();
  const [name, setName] = useState("");
  const mem = memory();
  const last = mem.lastVpk;
  const nameOf = useModLabels(last ? [last] : []);

  if (!s.userName && !s.nameSkipped)
    return (
      <div className="welcome">
        <form
          className="welcome-card"
          onSubmit={(e) => {
            e.preventDefault();
            if (name.trim()) setSettings({ userName: name.trim() });
          }}
        >
          <img className="welcome-logo" src={logoUrl} alt="" />
          <h1>Welcome to Deadforge</h1>
          <p className="muted">Before we start, what should I call you?</p>
          <input className="welcome-input" value={name} autoFocus placeholder="Your name" maxLength={40} onChange={(e) => setName(e.target.value)} />
          <button className="primary big" type="submit" disabled={!name.trim()}>
            Continue <ArrowRight size={16} />
          </button>
          <button className="ghost" type="button" onClick={() => setSettings({ nameSkipped: true })}>
            Skip
          </button>
        </form>
      </div>
    );

  return (
    <div className="welcome">
      <div className="welcome-card">
        <img className="welcome-logo" src={logoUrl} alt="" />
        <h1>
          {s.userName ? (
            <>
              {greeting()}, <span>{s.userName}</span>
            </>
          ) : (
            greeting()
          )}
        </h1>
        {last ? (
          <>
            <p className="muted">Would you like to start off from where we finished, or start a new session?</p>
            <div className="welcome-choices">
              <button className="welcome-choice primary-choice" onClick={onContinue} autoFocus>
                <History size={20} />
                <b>Continue where we left off</b>
                <span>
                  {nameOf(last)}
                  {mem.page && PAGE_NAMES[mem.page] ? ` · ${PAGE_NAMES[mem.page]}` : ""}
                </span>
              </button>
              <button className="welcome-choice" onClick={onNew}>
                <Sparkles size={20} />
                <b>New session</b>
                <span>Start on Home with nothing open</span>
              </button>
            </div>
          </>
        ) : (
          <>
            <p className="muted">Ready to make something?</p>
            <button className="primary big" onClick={onNew} autoFocus>
              Let's go <ArrowRight size={16} />
            </button>
          </>
        )}
      </div>
    </div>
  );
}
