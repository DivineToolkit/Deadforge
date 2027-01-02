import { useEffect, useState } from "react";
import { call, type Reply } from "../lib/call";
import { Folder, X } from "lucide-react";
import { fileCount, fileKind, fmtSize } from "./fileTypes";
import { grouped } from "../lib/numbers";

/** What the opened mod holds, shown when asked for. */
export default function VpkOverview({ onOpenDir, onClose }: { onOpenDir: (dir: string) => void; onClose: () => void }) {
  const [o, setO] = useState<Reply<"vpk_overview"> | null>(null);
  useEffect(() => {
    call("vpk_overview").then(setO, () => setO(null));
  }, []);
  if (!o)
    return (
      <p className="muted small" role="status">
        Counting…
      </p>
    );
  // File types merged by kind (texture, model, ...), biggest first.
  const kinds = new Map<string, { label: string; tone: string; count: number; bytes: number }>();
  for (const k of o.kinds) {
    const f = fileKind(k.ext);
    const e = kinds.get(f.id) ?? { label: f.label, tone: f.tone, count: 0, bytes: 0 };
    e.count += k.count;
    e.bytes += k.bytes;
    kinds.set(f.id, e);
  }
  const list = [...kinds.values()].sort((a, b) => b.bytes - a.bytes);
  const maxFolder = Math.max(1, ...o.folders.map((f) => f[2]));
  return (
    <div className="ov">
      <div className="ov-head">
        <div>
          <h2>{fileCount(o.files)}</h2>
          <p className="muted small">{fmtSize(o.bytes)} in this mod</p>
        </div>
        <button className="icon-btn" title="Close" aria-label="Close" onClick={onClose}>
          <X size={16} />
        </button>
      </div>
      <div className="ov-bar">
        {list.map((k) => (
          <span key={k.label} className={`ft-${k.tone}`} style={{ flexGrow: Math.max(k.bytes, o.bytes / 200) }} title={`${k.label}: ${fileCount(k.count)}, ${fmtSize(k.bytes)}`} />
        ))}
      </div>
      <div className="ov-legend">
        {list.map((k) => (
          <div key={k.label} className="ov-kind">
            <span className={`ov-dot ft-${k.tone}`} />
            <span>{k.label}</span>
            <span className="muted">{grouped(k.count)}</span>
            <span className="muted r">{fmtSize(k.bytes)}</span>
          </div>
        ))}
      </div>
      <div className="sec-title">Biggest folders</div>
      <div className="ov-folders">
        {o.folders.map(([f, n, b]) => (
          <button key={f} className="ov-folder" onClick={() => onOpenDir(f)} title={fileCount(n)}>
            <Folder size={13} />
            <span className="ov-fname">{f}</span>
            <span className="muted small">{fmtSize(b)}</span>
            <span className="ov-fbar" style={{ width: `${(b / maxFolder) * 100}%` }} />
          </button>
        ))}
      </div>
      <div className="sec-title">Biggest files</div>
      <div className="ov-files">
        {o.biggest.map(([p, s]) => {
          const k = fileKind(p.slice(p.lastIndexOf(".") + 1));
          return (
            <button key={p} className="ov-file" onClick={() => onOpenDir(p.slice(0, p.lastIndexOf("/")))} title={p}>
              <span className={`ov-icon ft-${k.tone}`}>
                <k.icon size={13} />
              </span>
              <span className="ov-fname">{p.slice(p.lastIndexOf("/") + 1)}</span>
              <span className="muted small">{fmtSize(s)}</span>
            </button>
          );
        })}
      </div>
    </div>
  );
}
