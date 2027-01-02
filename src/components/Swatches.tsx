// The main colors of an effect as small squares. Each file is read once, when it is first on the screen.
import { useEffect, useState } from "react";
import { editCall } from "../lib/editCall";
import { css, mainColors, toHex, type Rgb } from "../vfx/color";
import type { ColorSlot } from "../types";

/** Files read at the same time: a long list is scrolled through quickly. */
const AT_ONCE = 4;
let kept: { version: string; files: Map<string, Promise<Rgb[]>> } = { version: "", files: new Map() };
let reading = 0;
const waiting: (() => void)[] = [];

async function read(path: string): Promise<Rgb[]> {
  if (reading >= AT_ONCE) await new Promise<void>((go) => waiting.push(go));
  reading++;
  try {
    return mainColors((await editCall<ColorSlot[]>("vfx_scan", { path })).map((s) => s.rgb as Rgb));
  } catch {
    // The list says elsewhere that a file cannot be read.
    return [];
  } finally {
    reading--;
    waiting.shift()?.();
  }
}
function colorsOf(path: string, version: string) {
  if (kept.version !== version) kept = { version, files: new Map() };
  const known = kept.files.get(path);
  if (known) return known;
  const asked = read(path);
  kept.files.set(path, asked);
  return asked;
}

/** `version`: another text when the files are others. */
export default function Swatches({ path, version }: { path: string; version: string }) {
  const [colors, setColors] = useState<Rgb[]>([]);
  useEffect(() => {
    let live = true;
    // Not for a row that only flies past.
    const t = setTimeout(() => void colorsOf(path, version).then((c) => live && setColors(c)), 80);
    return () => {
      live = false;
      clearTimeout(t);
    };
  }, [path, version]);
  if (!colors.length) return null;
  return (
    <span className="swatches" role="img" aria-label={`Colors: ${colors.map(toHex).join(", ")}`} title="Its main colors, before your recolor">
      {colors.map((c) => (
        <i key={toHex(c)} style={{ background: css(c) }} />
      ))}
    </span>
  );
}
