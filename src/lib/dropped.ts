// Changes that went with a model they were made on, in words.

export type Dropped = { kind: string; path: string };

const WORDS: Record<string, string> = {
  voice: "voiceline",
  particle: "recolor",
  model: "earlier model swap",
  texture: "picture",
  material: "transparency",
  graph: "animation",
  clip: "animation clip",
  physics: "physics",
};

const base = (p: string) => p.split("/").pop() ?? p;

/** "picture of haze_body.vtex_c"; the whole path belongs in the tooltip. */
export function droppedText(d: Dropped): string {
  const what = d.kind === "clip" && d.path.endsWith(".vmdl_c") ? "camera fix" : WORDS[d.kind] ?? "change";
  return `${what}: ${base(d.path)}`;
}

/** What to say above the list; null when nothing went. */
export function droppedHead(dropped: Dropped[], by: "replace" | "revert"): string | null {
  if (!dropped.length) return null;
  const one = dropped.length === 1;
  if (by === "revert") return `${one ? "This change was" : "These changes were"} made on the replaced model, so ${one ? "it is" : "they are"} gone too. Undo brings everything back.`;
  return `The new model replaces files ${one ? "this change was" : "these changes were"} made on, so ${one ? "it was" : "they were"} removed. Undo brings everything back.`;
}

/** What the card's Undo does: right after the swap it takes back the whole step, later only this model. */
export const cardUndo = (noticeOpen: boolean): "step" | "model" => (noticeOpen ? "step" : "model");
