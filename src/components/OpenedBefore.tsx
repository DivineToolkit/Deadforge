import { Package } from "lucide-react";
import { useModLabels } from "../lib/modLabel";
import { shortFolder, type Recent } from "../lib/recent";

/** The mods opened before, one click away wherever a page needs a mod. */
export default function OpenedBefore({ recent, open }: { recent: Recent[]; open: (path: string) => void }) {
  const nameOf = useModLabels(recent.map((r) => r.path));
  if (!recent.length) return null;
  return (
    <div className="opened-before">
      <h4 className="pop-h">Opened before</h4>
      {recent.map((r) => (
        <button key={r.path} title={r.path} onClick={() => open(r.path)}>
          <Package size={15} /> <span>{nameOf(r.path)}</span>
          <small>{shortFolder(r.path)}</small>
        </button>
      ))}
    </div>
  );
}
