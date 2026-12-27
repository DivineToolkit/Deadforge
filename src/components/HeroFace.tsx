import { User } from "lucide-react";
import { call } from "../lib/call";
import { heroCode, heroFace, useHeroNames } from "../lib/heroes";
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
          load={() => call<{ data_url: string }>("preview_texture", { path: `panorama/images/heroes/${h}_sm_psd.vtex_c`, maxDim: 96 }).then((p) => p.data_url)}
          fallback={<User size={size * 0.55} />}
        />
      ) : (
        <User size={size * 0.55} />
      )}
    </span>
  );
}
