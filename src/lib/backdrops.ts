// The pictures behind the GMod theme's menu: Deadlock's own, read from the installed game.
import { call } from "./call.ts";
import { loaded } from "./picture.ts";

/** The game's full-screen hero backgrounds, as of December 2026. One the game drops is passed over. */
const HEROES =
  "abrams artist astro baba bebop billy calico chessmaster deadpack doorman drifter dynamo familiar fencer geist generic grey_talon haze infernus ivy kelvin krill lash magician mcginnis mina mirage necro nurse paradox patience pocket priest ratking seven shiv unicorn victor vindicta viscous vyper warden werewolf wraith yamato";
export const BACKDROPS = HEROES.split(" ").map((h) => `panorama/images/heroes/backgrounds/${h}_bg_psd.vtex_c`);

/** `list` in a random order. `random` gives 0 to 1, without 1. */
export function shuffled<T>(list: readonly T[], random: () => number = Math.random): T[] {
  const out = [...list];
  for (let i = out.length - 1; i > 0; i--) {
    const j = Math.floor(random() * (i + 1));
    [out[i], out[j]] = [out[j], out[i]];
  }
  return out;
}

/** The address of a game picture, "" when the game has none there. */
export async function gamePicture(path: string, max = 1920): Promise<string> {
  const ask = () => call("extractor_image", { path, max });
  try {
    return await ask();
  } catch {
    // The game's files are not open yet. An archive picked on the Extractor page stays.
    await call("extractor_open", { path: null });
    return ask();
  }
}

/** The next of `paths` that has a picture, starting after place `at`; it is ready to show. None: null. */
export async function nextPicture(paths: readonly string[], at: number, picture: (path: string) => Promise<string> = gamePicture, ready = loaded): Promise<{ at: number; url: string } | null> {
  for (let n = 1; n <= paths.length; n++) {
    const i = (at + n) % paths.length;
    try {
      const url = await picture(paths[i]);
      if (url) return { at: i, url: await ready(url) };
    } catch {
      /* the next one, then */
    }
  }
  return null;
}
