import { useState } from "react";
import { ChevronRight, Folder, FolderOpen, Package } from "lucide-react";
import type { HeroNames } from "../lib/commands.gen";
import { showError } from "../lib/call";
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

/** Up and Down go from folder to folder, Right and Left open and close, Enter and Space pick. */
function keys(e: React.KeyboardEvent<HTMLElement>) {
  const row = (e.target as HTMLElement).closest<HTMLElement>(".tnode");
  if (!row || e.ctrlKey || e.metaKey || e.altKey) return;
  const rows = [...e.currentTarget.querySelectorAll<HTMLElement>(".tnode")];
  const at = rows.indexOf(row);
  const open = row.getAttribute("aria-expanded") === "true";
  const turn = () => row.querySelector<HTMLElement>(".chev")?.click();
  const level = (r: HTMLElement) => Number(r.getAttribute("aria-level"));
  const above = () => rows.slice(0, at).reverse().find((r) => level(r) < level(row));
  const act: Record<string, (() => void) | undefined> = {
    ArrowDown: () => rows[at + 1]?.focus(),
    ArrowUp: () => rows[at - 1]?.focus(),
    Home: () => rows[0].focus(),
    End: () => rows[rows.length - 1].focus(),
    ArrowRight: () => (open ? rows[at + 1]?.focus() : turn()),
    ArrowLeft: () => (open ? turn() : above()?.focus()),
    Enter: () => row.click(),
    " ": () => row.click(),
  };
  const go = act[e.key];
  if (!go) return;
  e.preventDefault();
  go();
}

export default function FolderTree({ selected, onSelect, loadChildren }: Props) {
  return (
    <div className="ftree" role="tree" aria-label="Folders" onKeyDown={keys}>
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

  /** Whether the folder can be shown open. */
  async function ensureLoaded() {
    if (children !== null) return true;
    try {
      setChildren(await loadChildren(path));
      return true;
    } catch (e) {
      // Another try reads it again.
      showError(e);
      return false;
    }
  }

  // Root opens itself once.
  if (startOpen && !didAutoOpen) {
    setDidAutoOpen(true);
    setOpen(true);
    void ensureLoaded().then((ok) => !ok && setOpen(false));
  }

  async function toggleOpen(e: React.MouseEvent) {
    e.stopPropagation();
    if (open || (await ensureLoaded())) setOpen(!open);
  }

  const isSel = selected === path;
  const heroNames = useHeroNames();
  return (
    <div>
      <div
        className={"tnode" + (isSel ? " sel" : "")}
        role="treeitem"
        aria-level={depth + 1}
        aria-expanded={open}
        aria-selected={isSel}
        // One stop for Tab, and the arrow keys from there.
        tabIndex={depth === 0 || isSel ? 0 : -1}
        style={{ paddingLeft: 6 + depth * 14 }}
        onClick={async () => {
          onSelect(path);
          if (!open && (await ensureLoaded())) setOpen(true);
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
