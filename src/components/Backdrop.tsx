import { useEffect, useState } from "react";
import dusk from "../assets/backdrops/dusk.jpg";
import night from "../assets/backdrops/night.jpg";
import { BACKDROPS, nextPicture, shuffled } from "../lib/backdrops";
import { useSettings } from "../lib/settings";

const EACH = 14000;
/** Scenes made for Deadforge, for when the game is not found. */
const OWN = [dusk, night];

type Shown = { url: string; own: boolean };

/** The picture behind everything in the GMod theme. It changes on the main menu, and is blurred behind a page. */
export default function Backdrop({ menu }: { menu: boolean }) {
  const { reduceMotion } = useSettings();
  // The last one stays under the new one while that fades in.
  const [pics, setPics] = useState<Shown[]>([]);
  const [game, setGame] = useState<{ paths: string[]; at: number } | null>(null);
  const show = (p: Shown) => setPics((old) => (old[old.length - 1]?.url === p.url ? old : [...old.slice(-1), p]));

  useEffect(() => {
    let live = true;
    void (async () => {
      const paths = shuffled(BACKDROPS);
      const first = await nextPicture(paths, -1);
      if (!live) return;
      show(first ? { url: first.url, own: false } : { url: OWN[0], own: true });
      setGame({ paths: first ? paths : [], at: first?.at ?? 0 });
    })();
    return () => void (live = false);
  }, []);

  const cycles = menu && !reduceMotion && game !== null;
  useEffect(() => {
    if (!cycles || !game) return;
    let live = true;
    const t = setTimeout(async () => {
      const next = game.paths.length ? await nextPicture(game.paths, game.at) : null;
      if (!live) return;
      const at = next?.at ?? (game.at + 1) % OWN.length;
      show(next ? { url: next.url, own: false } : { url: OWN[at], own: true });
      setGame({ paths: next ? game.paths : [], at });
    }, EACH);
    return () => {
      live = false;
      clearTimeout(t);
    };
  }, [cycles, game]);

  return (
    <div className={"backdrop" + (menu ? " menu" : "")} aria-hidden>
      {pics.map((p) => (
        <div key={p.url} className={"backdrop-pic" + (p.own ? " own" : "")} style={{ backgroundImage: `url("${p.url}")` }} />
      ))}
    </div>
  );
}
