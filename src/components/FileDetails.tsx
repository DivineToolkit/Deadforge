import { copyText } from "../lib/copyText";
import { useEffect, useState, type ReactNode } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { Boxes, Copy, Download, Droplet, ImageUp, Loader2, Maximize2, MoreHorizontal, PackagePlus, Undo2 } from "lucide-react";
import { undoLast, useExternalEdits } from "../lib/edits";
import { editCall } from "../lib/editCall";
import type { ModelEditInfo, TexCards } from "../lib/commands.gen";
import { cardUndo, droppedHead, droppedText, type Dropped } from "../lib/dropped";
import { imageIn, pickImage, replaceImages } from "../lib/imageEdits";
import { shortPath } from "../lib/shortPath";
import { openMenu, type MenuItem } from "./ContextMenu";
import { fileKind, fmtSize } from "./fileTypes";
import Preview from "./Preview";

export type EntryInfo = { path: string; size: number; ext: string; origin: "mod" | "game" };
const baseName = (p: string) => p.slice(p.lastIndexOf("/") + 1);
const plural = (n: number, one: string) => `${n} ${one}${n === 1 ? "" : "s"}`;

type Props = {
  file: EntryInfo;
  /** Counts up when edits change what files look like. */
  ver: number;
  wide: boolean;
  onWide: () => void;
  onExtract: () => void;
  onVpk: () => void;
  onFolder: (dir: string) => void;
  onOpenModel: () => void;
  onPatched: () => void;
};

/** The picked file: what it looks like, and what can be done with it. */
export default function FileDetails(p: Props) {
  const { file } = p;
  const more: MenuItem[] = [
    { label: "Extract to a folder…", icon: Download, run: p.onExtract },
    { label: "Save as its own VPK…", icon: PackagePlus, run: p.onVpk },
    { label: "Copy path", icon: Copy, run: () => void copyText(file.path) },
  ];
  const Actions = file.ext === "vmdl_c" ? ModelActions : file.ext === "vtex_c" || file.ext === "vmat_c" ? PictureActions : PlainActions;
  return <Actions {...p} more={more} />;
}
type Acting = Props & { more: MenuItem[] };

function Frame({ file, ver, wide, onWide, onFolder, size, sizeHint, state, children }: Props & { size?: number; sizeHint?: string; /** What was done to it. */ state?: ReactNode; children: ReactNode }) {
  const k = fileKind(file.ext);
  const dir = file.path.slice(0, Math.max(0, file.path.lastIndexOf("/")));
  return (
    <aside className={"insp fb-insp" + (wide ? " wide" : "")} aria-label="The picked file">
      <Preview key={ver} path={file.path} ext={file.ext} wide={wide} onToggleWide={onWide} />
      <div className="fb-title">
        <h2 title={file.path}>{baseName(file.path)}</h2>
        <p className="muted small">
          {k.label},{" "}
          <span className="muted" title={sizeHint}>{fmtSize(size ?? file.size)}</span>
          {!state && file.origin === "game" && ", from the game"}
        </p>
        {dir && (
          <button className="fb-dir" title="Show its folder" onClick={() => onFolder(dir)}>
            {dir}
          </button>
        )}
      </div>
      {children}
    </aside>
  );
}

const More = ({ items }: { items: MenuItem[] }) => (
  <button className="icon-btn" title="More" aria-label="More" aria-haspopup="menu" onClick={(e) => openMenu(e, items)}>
    <MoreHorizontal size={16} />
  </button>
);
const Back = ({ off, onClick, title = "Back to the original" }: { off: boolean; onClick: () => void; title?: string }) => (
  <button className="icon-btn" disabled={off} title={title} aria-label={title} onClick={onClick}>
    <Undo2 size={16} />
  </button>
);

function PlainActions(p: Acting) {
  return (
    <Frame {...p}>
      <div className="insp-acts">
        <button className="primary" onClick={p.onExtract}>
          <Download size={15} /> Extract…
        </button>
        <More items={p.more.slice(1)} />
      </div>
    </Frame>
  );
}

/** A texture, or a material by its color texture: a picture of your own in its place, or only its see-through parts. */
function PictureActions(p: Acting) {
  const { file, ver, onPatched } = p;
  const material = file.ext === "vmat_c";
  const [cards, setCards] = useState<TexCards | null>(null);
  const [busy, setBusy] = useState("");
  const [err, setErr] = useState("");
  // What the last picture did besides, known until the file is left.
  const [notes, setNotes] = useState<string[]>([]);
  const [over, setOver] = useState(false);
  useEffect(() => {
    let live = true;
    editCall("texture_cards", { path: file.path })
      .then((c) => live && setCards(c))
      .catch(() => live && setCards(null));
    return () => {
      live = false;
    };
  }, [file.path, ver]);
  const run = async (what: () => Promise<boolean>) => {
    setErr("");
    try {
      if (await what()) onPatched();
    } catch (e) {
      setErr(String(e));
    } finally {
      setBusy("");
    }
  };
  const replace = (picture: File) =>
    run(async () => {
      const x = (await replaceImages([file.path], picture, () => baseName(file.path), () => setBusy("Replacing…")))?.[0];
      if (!x) return false;
      setNotes([
        ...(x.material ? [`${baseName(x.material)} was solid. It now lets the clear parts of your picture through.`] : []),
        ...(x.skipped?.length ? [`Another copy of the picture keeps the old one: ${x.skipped.join("; ")}`] : []),
      ]);
      return true;
    });
  const alpha = (outline: boolean) =>
    run(async () => {
      const png = await open({ multiple: false, title: "PNG with the transparency to use", filters: [{ name: "PNG", extensions: ["png"] }] });
      if (typeof png !== "string") return false;
      setBusy("Taking its transparency…");
      await editCall("texture_alpha", { path: file.path, pngPath: png, outline });
      return true;
    });
  const revert = () =>
    run(async () => {
      const files = [...new Set([...(cards?.picture_files ?? []), ...(cards?.alpha_files ?? [])])];
      await editCall("texture_revert", { paths: files, material: material ? file.path : null });
      setNotes([]);
      return true;
    });
  const done = !!cards && (!!cards.picture || !!cards.alpha);
  return (
    <div
      className={"fb-drop" + (over ? " drop" : "")}
      onDragOver={(e) => (e.preventDefault(), setOver(true))}
      onDragLeave={() => setOver(false)}
      onDrop={(e) => {
        const f = imageIn(e.dataTransfer);
        setOver(false);
        if (!f) return;
        e.preventDefault();
        void replace(f);
      }}
    >
      <Frame {...p} state={done}>
        <div className="insp-acts">
          <button className="primary" disabled={!!busy} title={material ? "Your own picture in place of this material's color texture. Use the same layout." : "Your own picture in place of this one. You can also drop it here."} onClick={() => void pickImage().then((f) => (f ? replace(f) : undefined))}>
            {busy ? <Loader2 size={15} className="spin" /> : <ImageUp size={15} />} {busy || "Replace…"}
          </button>
          {done && <Back off={!!busy} onClick={() => void revert()} />}
          <More
            items={[
              { label: "Take only a PNG's transparency…", icon: Droplet, off: !!busy, run: () => void alpha(true) },
              ...(material ? [{ label: "The same, with dark outlines…", icon: Droplet, off: !!busy, run: () => void alpha(false) }] : []),
              "line",
              ...p.more,
            ]}
          />
        </div>
        {done && (
          <p className="fb-note">
            {cards.picture ? "Your picture is in." : "The transparency of your PNG is in."}
            {cards.alpha && ` ${Math.round(cards.transparent * 100)}% of it is see-through.`}
            {cards.outline && " Cut-out parts have no dark outline."}
          </p>
        )}
        {notes.map((n) => (
          <p key={n} className="muted small">
            {n}
          </p>
        ))}
        {err && <p className="vfx-err small">{err}</p>}
      </Frame>
    </div>
  );
}

/** Put another model (from a VPK, or a compiled .vmdl_c on disk) in place of this one. */
function ModelActions(p: Acting) {
  const { file, onPatched } = p;
  const [edit, setEdit] = useState<ModelEditInfo | null>(null);
  const [choices, setChoices] = useState<{ source: string; models: string[] } | null>(null);
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState("");
  // What went with the last swap or revert; gone after any later change.
  const [note, setNote] = useState<{ head: string; list: Dropped[] } | null>(null);
  const [showMissing, setShowMissing] = useState(false);
  const load = () =>
    editCall("model_edits")
      .then((l) => setEdit(l.find((e) => e.target === file.path) ?? null))
      .catch(() => {});
  useEffect(() => {
    setNote(null);
    void load();
  }, [file.path]);
  useExternalEdits(load);
  useEffect(() => {
    if (!note) return;
    const clear = () => setNote(null);
    window.addEventListener("df-edits", clear);
    window.addEventListener("df-undo", clear);
    return () => {
      window.removeEventListener("df-edits", clear);
      window.removeEventListener("df-undo", clear);
    };
  }, [note]);
  const tell = (list: Dropped[], by: "replace" | "revert") => {
    const head = droppedHead(list, by);
    setNote(head ? { head, list } : null);
  };
  async function replace(source: string, model?: string) {
    setBusy(true);
    setErr("");
    try {
      const r = await editCall("model_replace", { target: file.path, source, model: model ?? null });
      tell(r.dropped, "replace");
      setEdit(r);
      setChoices(null);
      onPatched();
    } catch (e) {
      setErr(String(e));
    } finally {
      setBusy(false);
    }
  }
  async function pick() {
    const src = await open({
      multiple: false,
      title: "New model: a mod VPK or a compiled .vmdl_c",
      filters: [{ name: "Model or VPK", extensions: ["vpk", "vmdl_c"] }],
    });
    if (typeof src !== "string") return;
    setErr("");
    try {
      const models = await editCall("model_sources", { source: src });
      const name = baseName(file.path);
      const auto = models.find((m) => m === file.path) ?? models.find((m) => baseName(m) === name) ?? (models.length === 1 ? models[0] : null);
      if (auto) await replace(src, auto);
      else setChoices({ source: src, models });
    } catch (e) {
      setErr(String(e));
    }
  }
  async function undo() {
    setErr("");
    try {
      if (cardUndo(!!note) === "step") {
        await undoLast();
        onPatched();
        return;
      }
      const gone = await editCall("model_revert", { targets: [file.path] });
      tell(gone, "revert");
    } catch (e) {
      setErr(String(e));
      return;
    }
    setEdit(null);
    onPatched();
  }
  return (
    <Frame {...p} size={edit?.bytes} sizeHint={edit && edit.files > 1 ? `With all ${edit.files} files that come with it` : undefined} state={!!edit}>
      <div className="insp-acts">
        <button className="primary" title="The whole model, with its animations and materials" onClick={p.onOpenModel}>
          <Maximize2 size={15} /> Open viewer
        </button>
        <More items={p.more} />
      </div>
      <div className="insp-acts">
        <button className="fb-wide" disabled={busy} title="Another model in place of this one, from a mod or a compiled .vmdl_c. Its materials and textures come along. One made for the same hero fits best." onClick={() => void pick()}>
          {busy ? <Loader2 size={15} className="spin" /> : <Boxes size={15} />} {busy ? "Gathering files…" : "Replace model…"}
        </button>
        {(edit || note) && !busy && <Back off={false} title={note ? "Undo" : "Back to the original model"} onClick={() => void undo()} />}
      </div>
      {edit && (
        <p className="fb-note">
          Now <b title={edit.model}>{baseName(edit.model)}</b> from <b title={edit.source}>{shortPath(edit.source)}</b>, with {plural(edit.files, "file")}.
        </p>
      )}
      {edit && edit.missing.length > 0 && (
        <div className="fb-note warn">
          {plural(edit.missing.length, "file")} it needs {edit.missing.length === 1 ? "was" : "were"} not found anywhere.
          <button className="small-btn" onClick={() => setShowMissing((v) => !v)}>
            {showMissing ? "Hide" : "Show"}
          </button>
          {showMissing && <span className="mono">{edit.missing.join("\n")}</span>}
        </div>
      )}
      {choices && (
        <div className="fb-choices">
          <span className="muted small">That VPK has {choices.models.length} models. Which one?</span>
          {choices.models.map((m) => (
            <button key={m} disabled={busy} onClick={() => void replace(choices.source, m)} title={m}>
              <b>{baseName(m)}</b>
              <small>{m.slice(0, Math.max(0, m.lastIndexOf("/")))}</small>
            </button>
          ))}
        </div>
      )}
      {note && (
        <div className="fb-note warn">
          {note.head}
          <ul>
            {note.list.map((d) => (
              <li key={d.kind + d.path} title={d.path}>
                {droppedText(d)}
              </li>
            ))}
          </ul>
        </div>
      )}
      {err && <p className="vfx-err small">{err}</p>}
    </Frame>
  );
}
