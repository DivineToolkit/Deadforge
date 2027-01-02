import { useEffect, useRef, useState } from "react";
import { BACKDROPS, nextPicture, shuffled } from "../lib/backdrops";
import { useSettings } from "../lib/settings";

const EACH = 14000;

/** Behind everything in the GMod theme: the game's hero backgrounds, on plain purple. They change on the main menu, and are blurred behind a page. */
export default function Backdrop({ menu }: { menu: boolean }) {
  const { reduceMotion } = useSettings();
  const [paths] = useState(() => shuffled(BACKDROPS));
  // The place in `paths` of the one that shows; -1 = none yet.
  const [at, setAt] = useState(-1);
  // The one that shows, and the one before it, which fades out.
  const [art, setArt] = useState<string[]>([]);
  const busy = useRef(false);
  const next = async () => {
    if (busy.current) return;
    busy.current = true;
    const p = await nextPicture(paths, at);
    busy.current = false;
    if (!p) return;
    setAt(p.at);
    setArt((old) => (old[old.length - 1] === p.url ? old : [...old.slice(-1), p.url]));
  };

  // Without a game there is none. It may be found by the time the menu is back.
  useEffect(() => {
    if (at < 0) void next();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [menu]);

  useEffect(() => {
    if (!menu || reduceMotion || at < 0) return;
    const t = setTimeout(() => void next(), EACH);
    return () => clearTimeout(t);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [menu, reduceMotion, at]);

  return (
    <div className={"backdrop" + (menu ? " menu" : "")} aria-hidden>
      {art.map((url, i) => (
        <div key={url} className={"backdrop-pic" + (i < art.length - 1 ? " out" : "")} style={{ backgroundImage: `url("${url}")` }} />
      ))}
    </div>
  );
}
