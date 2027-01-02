// Where the game's own VPK is, remembered between starts.
const KEY = "dl.gameVpk";
/** Set once the path was picked by hand: then it counts wherever it is. */
const BY_HAND = "dl.gameVpk.picked";

/** The game keeps it in its `citadel` folder. */
const isTheGames = (p: string) => /[\\/]citadel[\\/][^\\/]+$/i.test(p);

export function savedGame(): string | null {
  try {
    const p = localStorage.getItem(KEY);
    // Older versions could take a mod called pak01_dir.vpk for the game, and kept it.
    return p && (isTheGames(p) || localStorage.getItem(BY_HAND) === p) ? p : null;
  } catch {
    return null;
  }
}

export function rememberGame(p: string, byHand = false) {
  try {
    if (!byHand && !isTheGames(p) && localStorage.getItem(BY_HAND) !== p) return;
    localStorage.setItem(KEY, p);
    if (byHand) localStorage.setItem(BY_HAND, p);
  } catch {
    /* storage is optional */
  }
}
