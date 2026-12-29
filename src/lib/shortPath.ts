/** A path of at most `most` letters where that can be: the start and the end of it, for they say the most. */
export function shortPath(path: string, most = 34): string {
  if (path.length <= most) return path;
  const by = path.includes("\\") ? "\\" : "/";
  const parts = path.split(by);
  const last = parts.pop()!;
  const head = parts[0] + by + "…";
  let tail = by + last;
  while (parts.length > 1 && (head + by + parts[parts.length - 1] + tail).length <= most) tail = by + parts.pop() + tail;
  return head + tail;
}
