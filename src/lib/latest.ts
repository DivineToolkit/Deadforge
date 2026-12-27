/** Of requests whose replies can arrive in any order, only the latest counts. */
export function latest() {
  let n = 0;
  /** Call when a request goes out; the answer says whether it is still the latest. */
  return () => {
    const mine = ++n;
    return () => mine === n;
  };
}
