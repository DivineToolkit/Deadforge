import { Image } from "lucide-react";
import { heroCode, heroFace, portraitPath, useHeroNames } from "../lib/heroes";
import { pictureUrl } from "../lib/picture";
import Thumb from "./Thumb";

/** Where a page gets the game's pictures from, when that is not the open mod. */
export type FaceFrom = { id: string; load: (path: string) => Promise<string> };

/** A hero's little portrait, from the game. */
export default function HeroFace({ hero, size = 26, from }: { hero: string | null | undefined; size?: number; from?: FaceFrom }) {
  const names = useHeroNames();
  const h = hero && heroFace(heroCode(hero, names));
  return (
    <span className="hero-face" style={{ width: size, height: size }}>
      {h ? (
        <Thumb
          key={h}
          id={(from?.id ?? "face") + ":" + h}
          load={() => (from ? from.load(portraitPath(h)) : pictureUrl(portraitPath(h), 96))}
          fallback={<Image size={size * 0.55} />}
        />
      ) : (
        <Image size={size * 0.55} />
      )}
    </span>
  );
}
