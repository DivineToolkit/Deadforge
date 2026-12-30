import { useEffect, useLayoutEffect, useState } from "react";

/** One step of the welcome tour: `target` is a `data-tour` name to point at (none = centered). */
export type TourStep = { title: string; text: string; target?: string };

export const TOUR: TourStep[] = [
  { title: "Welcome to Deadforge", text: "A quick look at what everything does. It takes about a minute, and you can skip it any time." },
  { target: "browser", title: "Start by opening a mod", text: "The VPK Browser opens a mod's .vpk file. You can look through every file, preview textures, models and sounds, and extract them." },
  { target: "voicelines", title: "Voicelines", text: "Listen to any hero's lines, replace them with your own audio or mute them." },
  { target: "vfx", title: "Recolor", text: "Change the colors of ability effects, with a before and after preview." },
  { target: "effects", title: "Effects", text: "Watch any effect of the game and see what it is made of. Change its parts, or build a new effect of your own." },
  { target: "anims", title: "Animations", text: "Watch a hero's animations, pick which one plays where (like hero select), and soften awkward neck turns." },
  { target: "images", title: "Icons & HUD", text: "Change hero portraits, ability and item icons, and other pictures of the game's screens, or recolor many at once." },
  { target: "select", title: "Hero select", text: "Change how a hero looks on the select screen: the title, the name and the pictures." },
  { target: "physics", title: "Physics", text: "Tune how hair and cloth move, with a live preview." },
  { target: "extract", title: "Extractor", text: "Get the game's models out, ready to open in Blender. No mod needed." },
  { title: "Save your changes", text: "Once a mod is open, a bar at the top right counts your changes. Press Save there (or Ctrl+S) to keep them. Changes have to be saved before they go into the game." },
  { target: "mods", title: "Mod Library", text: "Every mod in your game's addons folder, newest first. Name them, add a thumbnail, and note the author and license." },
  { target: "opened", title: "Your opened mod", text: "The mod you're working on shows here. Each page has Test in game, which puts your changes into the game so you can check them." },
  { target: "settings", title: "Settings and themes", text: "Pick a theme, change the interface size, and choose what Deadforge remembers between runs. You can replay this tour from here too." },
];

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

  // Card next to the highlighted element (right of the sidebar), or in the middle.
  const zoom = Number(getComputedStyle(document.documentElement).zoom) || 1;
  const card: React.CSSProperties = box
    ? { left: box.right / zoom + 16, top: Math.max(16, Math.min(box.top / zoom - 8, window.innerHeight / zoom - 220)) }
    : { left: "50%", top: "40%", transform: "translate(-50%, -50%)" };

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
