/** Where most of `values` lie: what is set apart from them by more than `gap` of the whole is left out. */
export function mainSpan(values: number[], gap = 0.05): [number, number] {
  const v = [...values].sort((a, b) => a - b);
  const wide = (v[v.length - 1] - v[0]) * gap;
  let best: [number, number, number] = [0, 0, 0];
  for (let from = 0, i = 1; i <= v.length; i++)
    if (i === v.length || v[i] - v[i - 1] > wide) {
      if (i - from > best[2]) best = [v[from], v[i - 1], i - from];
      from = i;
    }
  return [best[0], best[1]];
}
