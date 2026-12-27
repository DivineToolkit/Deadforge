/** Of requests whose replies can arrive in any order, only the latest counts. */
export function latest() {
  let n = 0;
  /** Call when a request goes out; the answer says whether it is still the latest. */
  return () => {
    const mine = ++n;
    return () => mine === n;
  };
}

/**
 * Which replies of a folder list to apply: the latest request's, and a re-read of the shown folder
 * unless a later one is shown already, so that a click that fails leaves no stale list.
 */
export function listReplies() {
  let asked = 0;
  let applied = 0;
  return () => {
    const mine = ++asked;
    return {
      latest: () => mine === asked,
      apply(reread: boolean) {
        if (mine < applied || (mine !== asked && !reread)) return false;
        applied = mine;
        return true;
      },
    };
  };
}
