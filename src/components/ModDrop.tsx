import { useEffect, useRef, useState } from "react";
import { PackagePlus } from "lucide-react";
import { addDropped, noMod } from "../lib/addMods";
import { toast } from "../lib/toast";
import "./mod-drop.css";

/** Whether what is dragged may be a mod. Pictures and sounds are for the page under them. */
const mayBeMod = (d: DataTransfer | null) => {
  const items = [...(d?.items ?? [])].filter((i) => i.kind === "file");
  return items.length > 0 && items.every((i) => !/^(image|audio|video|font|text|model)\//.test(i.type));
};

/** A mod can be dropped anywhere on the window: it goes to the game's addons folder. */
export default function ModDrop({ onDrop }: { /** Before the files are read. */ onDrop: () => void }) {
  const [over, setOver] = useState(false);
  const go = useRef(onDrop);
  go.current = onDrop;
  useEffect(() => {
    // Leaving one part of the window for another leaves the first: only the last one out counts.
    let depth = 0;
    const enter = (e: DragEvent) => {
      if (!mayBeMod(e.dataTransfer)) return;
      depth++;
      setOver(true);
    };
    const leave = () => {
      if (depth && !--depth) setOver(false);
    };
    const hover = (e: DragEvent) => {
      if (!mayBeMod(e.dataTransfer)) return;
      e.preventDefault();
      e.dataTransfer!.dropEffect = "copy";
    };
    const drop = (e: DragEvent) => {
      depth = 0;
      setOver(false);
      // Also a file no page takes: the window must not go to it.
      if (e.dataTransfer?.files.length) e.preventDefault();
      if (!mayBeMod(e.dataTransfer)) return;
      const all = [...e.dataTransfer!.files];
      const files = all.filter((f) => /\.(vpk|zip)$/i.test(f.name));
      if (!files.length) {
        const why = noMod([...e.dataTransfer!.items].some((i) => i.webkitGetAsEntry?.()?.isDirectory), all.map((f) => f.name));
        if (why) (e.stopPropagation(), toast(why));
        return;
      }
      // A sound pack in a zip dropped on "Your sounds" is not taken away from it: no page takes these two.
      e.stopPropagation();
      go.current();
      void addDropped(files);
    };
    window.addEventListener("dragenter", enter, true);
    window.addEventListener("dragleave", leave, true);
    window.addEventListener("dragover", hover);
    window.addEventListener("drop", drop, true);
    return () => {
      window.removeEventListener("dragenter", enter, true);
      window.removeEventListener("dragleave", leave, true);
      window.removeEventListener("dragover", hover);
      window.removeEventListener("drop", drop, true);
    };
  }, []);
  if (!over) return null;
  return (
    <div className="mod-drop" aria-hidden="true">
      <div>
        <PackagePlus size={34} strokeWidth={1.6} />
        <b>Drop to add it to your mods</b>
        <span>.vpk, or a .zip with one in it</span>
      </div>
    </div>
  );
}
