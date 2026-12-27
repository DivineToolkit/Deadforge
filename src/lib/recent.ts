// The opened mod and the ones opened before, as lists and values: what an opening and a move make of them.

/** What the app shell shows about the opened mod. */
export type Opened = { path: string; files: number; game: string | null };

/** A VPK opened before. */
export type Recent = { path: string; files: number; at: number };

/** The list, newest first, once the mod at `path` was opened. */
export const withOpened = (list: Recent[], path: string, files: number, at: number): Recent[] => [{ path, files, at }, ...list.filter((r) => r.path !== path)].slice(0, 8);

/** The list once the mod at `from` was moved to `to`: it keeps its place, and what was at `to` before is gone. */
export const withMoved = (list: Recent[], from: string, to: string): Recent[] =>
  from === to ? list : list.filter((r) => r.path !== to).map((r) => (r.path === from ? { ...r, path: to } : r));

/** The open mod is at `path` now; nothing else about it changed. */
export const movedTo = (o: Opened | null, path: string): Opened | null => o && { ...o, path };

/** The game's own pak: it has the name the first installed mod gets, so it has to be told apart. */
export const isGamePak = (path: string) => /[\\/]citadel[\\/]pak01_dir\.vpk$/i.test(path);

/** The last folders of the file, which are what tell two files of one name apart. */
export function shortFolder(path: string): string {
  const folders = path.split(/[\\/]/).slice(0, -1);
  return (folders.length > 3 ? "…/" : "") + folders.slice(-3).join("/");
}
