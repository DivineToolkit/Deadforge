import { useEffect, useState } from "react";
import construct from "../assets/backdrops/construct.jpg";
import dusk from "../assets/backdrops/dusk.jpg";
import night from "../assets/backdrops/night.jpg";
import { useSettings } from "../lib/settings";

/** Scenes made for Deadforge (no game artwork). The names are the ones in BACKDROPS. */
const SCENES = [
  { id: "construct", url: construct },
  { id: "dusk", url: dusk },
  { id: "night", url: night },
];
const EACH = 14000;

/** The picture behind everything. It drifts and changes on the main menu, and is blurred behind a page. */
export default function Backdrop({ menu }: { menu: boolean }) {
  const { backdrop, reduceMotion } = useSettings();
  const picked = SCENES.findIndex((s) => s.id === backdrop);
  const [turn, setTurn] = useState(0);
  const cycles = picked < 0 && menu && !reduceMotion;
  useEffect(() => {
    if (!cycles) return;
    const t = setInterval(() => setTurn((n) => (n + 1) % SCENES.length), EACH);
    return () => clearInterval(t);
  }, [cycles]);
  const at = picked < 0 ? turn : picked;
  return (
    <div className={"backdrop" + (menu ? " menu" : "")} aria-hidden>
      {SCENES.map((s, i) => (
        <div key={s.id} className={"backdrop-pic" + (i === at ? " on" : "")} style={{ backgroundImage: `url(${s.url})` }} />
      ))}
    </div>
  );
}
