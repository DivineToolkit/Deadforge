import { useState } from "react";
import { ChevronRight, Folder, FolderOpen, Package } from "lucide-react";
import type { HeroNames } from "../lib/commands.gen";
import { heroLabel, useHeroNames } from "../lib/heroes";
import { grouped } from "../lib/numbers";

/** A hero's folder (models/heroes_staging/astro): show "Holliday (astro)". */
export function folderLabel(path: string, name: string, names: HeroNames) {
  const parent = path.split("/").slice(-2, -1)[0] ?? "";
  return /hero/i.test(parent) ? heroLabel(name, names) : name;
}

type Folder = { name: string; file_count: number };

type Props = {
  /** Currently selected folder path ("" = root). */
  selected: string;
  onSelect: (dir: string) => void;
  loadChildren: (dir: string) => Promise<Folder[]>;
};

export default function FolderTree({ selected, onSelect, loadChildren }: Props) {
  return (
    <div className="ftree">
      <Node
        name="All files"
        path=""
        count={undefined}
        depth={0}
        selected={selected}
        onSelect={onSelect}
        loadChildren={loadChildren}
        startOpen
      />
    </div>
  );
}

type NodeProps = Props & {
  name: string;
  path: string;
  count: number | undefined;
  depth: number;
  startOpen?: boolean;
};

function Node({ name, path, count, depth, selected, onSelect, loadChildren, startOpen }: NodeProps) {
  const [open, setOpen] = useState(false);
  const [children, setChildren] = useState<Folder[] | null>(null);
  const [didAutoOpen, setDidAutoOpen] = useState(false);

  async function ensureLoaded() {
    if (children === null) setChildren(await loadChildren(path));
  }

  // Root opens itself once.
  if (startOpen && !didAutoOpen) {
    setDidAutoOpen(true);
    setOpen(true);
    void ensureLoaded();
  }

  async function toggleOpen(e: React.MouseEvent) {
    e.stopPropagation();
    if (!open) await ensureLoaded();
    setOpen(!open);
  }

  const isSel = selected === path;
  const heroNames = useHeroNames();
  return (
    <div>
      <div
        className={"tnode" + (isSel ? " sel" : "")}
        style={{ paddingLeft: 6 + depth * 14 }}
        onClick={async () => {
          onSelect(path);
          if (!open) {
            await ensureLoaded();
            setOpen(true);
          }
        }}
      >
        <span className={"chev" + (open ? " open" : "")} onClick={toggleOpen}>
          <ChevronRight size={13} />
        </span>
        <span className="ticon">{depth === 0 ? <Package size={14} /> : open ? <FolderOpen size={14} /> : <Folder size={14} />}</span>
        <span className="tname">{folderLabel(path, name, heroNames)}</span>
        {count !== undefined && <span className="tcount">{grouped(count)}</span>}
      </div>
      {open &&
        children?.map((c) => (
          <Node
            key={c.name}
            name={c.name}
            path={path ? `${path}/${c.name}` : c.name}
            count={c.file_count}
            depth={depth + 1}
            selected={selected}
            onSelect={onSelect}
            loadChildren={loadChildren}
          />
        ))}
    </div>
  );
}
