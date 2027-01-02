import { useEffect, useState } from "react";
import { BACKDROPS, gamePicture, shuffled } from "../lib/backdrops";
import { heroCode, heroFace, useHeroNames } from "../lib/heroes";
import { loaded, pictureUrl } from "../lib/picture";
import { memory } from "../lib/settings";

const fileOf = (path: string) => path.split("/").pop()!.replace("_bg_psd.vtex_c", "");
/** As the open mod has it, else the game's own. None: "". */
const picture = (path: string, max: number) =>
  pictureUrl(path, max)
    .catch(() => gamePicture(path, max))
    .then(loaded)
    .catch(() => "");

/** On Home: the portrait of a hero on that hero's background, both the game's or the mod's. `hero`: whom the mod is about. */
export default function HomeArt({ hero, mod }: { hero: string | null; mod: string | null }) {
  const names = useHeroNames();
  const [some] = useState(() => shuffled(BACKDROPS)[0]);
  const [art, setArt] = useState<{ behind: string; face: string } | null>(null);
  const want = hero ?? memory().hero ?? null;
  const ready = Object.keys(names.game).length > 0;
  useEffect(() => {
    if (!ready) return;
    let live = true;
    const back = BACKDROPS.find((p) => want && heroCode(fileOf(p), names) === want) ?? some;
    const code = want ?? heroCode(fileOf(back), names);
    void Promise.all([picture(back, 1280), picture(`panorama/images/heroes/${heroFace(code)}_card_psd.vtex_c`, 512)]).then(([behind, face]) => live && setArt({ behind, face }));
    return () => {
      live = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [want, mod, ready]);
  if (!art || (!art.behind && !art.face)) return null;
  return (
    <div className="home-art" key={art.behind + art.face} aria-hidden>
      {art.behind && <i style={{ backgroundImage: `url("${art.behind}")` }} />}
      {art.face && <img src={art.face} alt="" draggable={false} />}
    </div>
  );
}
