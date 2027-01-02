import { useEffect, useLayoutEffect, useState } from "react";

/** One step of the welcome tour: `target` is a `data-tour` name to point at (none = centered). */
export type TourStep = { title: string; text: string; target?: string };

export const TOUR: TourStep[] = [
  { title: "Welcome to Deadforge", text: "A quick look around. It takes about a minute, and you can skip it any time." },
  { target: "opened", title: "Open a mod", text: "The mod you work on shows here. Click it to open one, or drop a .vpk or .zip anywhere on the window." },
  { target: "browser", title: "VPK Browser", text: "Every file in the mod, with pictures. Pick one to look at it, replace it or extract it." },
  { target: "mods", title: "Mod Library", text: "The mods in your game. Add new ones, switch them on and off, or remove them." },
  { target: "voicelines", title: "Voicelines", text: "Listen to any hero, and replace or remove lines, one at a time or many at once." },
  { target: "vfx", title: "Recolor", text: "Give ability effects other colors, and see before and after side by side." },
  { target: "effects", title: "Effects", text: "Play any effect of the game, change its parts, or build one of your own." },
  { target: "anims", title: "Animations", text: "Choose which animation plays where, such as on the hero select screen." },
  { target: "images", title: "Icons & HUD", text: "Change portraits, icons and other pictures of the game's screens. Your picture is fitted for you." },
  { target: "select", title: "Hero select", text: "Change a hero's title, name and art on the select screen." },
  { target: "physics", title: "Physics", text: "Change how hair and cloth move, and watch it as you do." },
  { target: "extract", title: "Extractor", text: "Get the game's models, ready for Blender. No mod needed." },
  { target: "test", title: "See it in the game", text: "Save keeps your changes. Test in game puts them into Deadlock and starts it. Export makes a file to share." },
  { target: "settings", title: "Settings", text: "Themes, sizes and preloading. You can take this tour again from there." },
];

/** As wide as the style makes it. */
const CARD = 340;

export default function Tour({ onDone }: { onDone: () => void }) {
  const [i, setI] = useState(0);
  const [box, setBox] = useState<DOMRect | null>(null);
  const step = TOUR[i];
  const last = i === TOUR.length - 1;

  useLayoutEffect(() => {
    const find = () => {
      const el = step.target ? document.querySelector(`[data-tour="${step.target}"]`) : null;
      setBox(el ? el.getBoundingClientRect() : null);
    };
    find();
    window.addEventListener("resize", find);
    return () => window.removeEventListener("resize", find);
  }, [step]);

  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (e.key === "Escape") onDone();
      if (e.key === "ArrowRight" || e.key === "Enter") last ? onDone() : setI((n) => n + 1);
      if (e.key === "ArrowLeft") setI((n) => Math.max(0, n - 1));
    };
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  }, [last, onDone]);

  // Card next to the highlighted element: right of the sidebar, under the top bar, or in the middle.
  const zoom = Number(getComputedStyle(document.documentElement).zoom) || 1;
  const wide = window.innerWidth / zoom;
  const card: React.CSSProperties = !box
    ? { left: "50%", top: "40%", transform: "translate(-50%, -50%)" }
    : box.bottom / zoom < 60
      ? { left: Math.max(16, Math.min(box.left / zoom, wide - CARD - 16)), top: box.bottom / zoom + 16 }
      : { left: box.right / zoom + 16, top: Math.max(16, Math.min(box.top / zoom - 8, window.innerHeight / zoom - 220)) };

  return (
    <>
      <div className="tour-dim" />
      {box && <div className="tour-ring" style={{ left: box.left / zoom - 4, top: box.top / zoom - 4, width: box.width / zoom + 8, height: box.height / zoom + 8 }} />}
      <div className="tour-card" style={card} role="dialog" aria-label={step.title}>
        <h3>{step.title}</h3>
        <p>{step.text}</p>
        <div className="tour-foot">
          <div className="tour-dots">
            {TOUR.map((_, n) => (
              <i key={n} className={n === i ? "on" : ""} />
            ))}
          </div>
          {!last && (
            <button className="ghost" onClick={onDone}>
              Skip
            </button>
          )}
          {i > 0 && <button onClick={() => setI(i - 1)}>Back</button>}
          <button className="primary" onClick={() => (last ? onDone() : setI(i + 1))}>
            {last ? "Done" : "Next"}
          </button>
        </div>
      </div>
    </>
  );
}
