import { Image } from "lucide-react";
import { heroCode, heroFace, useHeroNames } from "../lib/heroes";
import { pictureUrl } from "../lib/picture";
import Thumb from "./Thumb";

/** A hero's little portrait, from the game. */
export default function HeroFace({ hero, size = 26 }: { hero: string | null | undefined; size?: number }) {
  const names = useHeroNames();
  const h = hero && heroFace(heroCode(hero, names));
  return (
    <span className="hero-face" style={{ width: size, height: size }}>
      {h ? (
        <Thumb
          key={h}
          id={"face:" + h}
          load={() => pictureUrl(`panorama/images/heroes/${h}_sm_psd.vtex_c`, 96)}
          fallback={<Image size={size * 0.55} />}
        />
      ) : (
        <Image size={size * 0.55} />
      )}
    </span>
  );
}
