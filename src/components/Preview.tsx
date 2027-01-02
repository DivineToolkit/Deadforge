import { useEffect, useState, type ReactNode } from "react";
import { call } from "../lib/call";
import { fetchOpening } from "../lib/backend";
import type { BoneConstraint, TexturePreview } from "../types";
import { Bone, Clapperboard, Layers, Loader2, Maximize2, Minimize2, Triangle } from "lucide-react";
import { fileKind } from "./fileTypes";
import ModelPreview from "./ModelPreview";
import { grouped } from "../lib/numbers";

type Summary = { stats: { triangles: number; bones: number; clips: number }; materials: unknown[]; constraints?: BoneConstraint[] };

/** The model in 3D inline, with its numbers. */
function ModelInline({ path, wide, after }: { path: string; wide: boolean; after: ReactNode }) {
  const [sum, setSum] = useState<Summary | null>(null);
  useEffect(() => {
    let live = true;
    call("model_preview", { path }).then((s) => live && setSum(s as Summary), () => {});
    return () => {
      live = false;
    };
  }, [path]);
  return (
    <>
      <ModelPreview
        id={path}
        load={() => call("model_preview_glb", { path })}
        opening={() => fetchOpening(path)}
        constraints={sum?.constraints}
        height={wide ? 460 : 250}
        after={after}
      />
      {sum && (
        <div className="ex2-stats">
          <span>
            <Triangle size={13} /> {grouped(sum.stats.triangles)} triangles
          </span>
          <span>
            <Bone size={13} /> {sum.stats.bones} bones
          </span>
          <span>
            <Layers size={13} /> {sum.materials.length} materials
          </span>
          <span>
            <Clapperboard size={13} /> {sum.stats.clips} animations
          </span>
        </div>
      )}
    </>
  );
}

/** A sound, playable. */
function SoundInline({ path }: { path: string }) {
  const [url, setUrl] = useState<string | null>(null);
  const [err, setErr] = useState("");
  useEffect(() => {
    let u: string | null = null;
    let live = true;
    call("voice_audio", { clip: path })
      .then((b) => {
        if (!live) return;
        u = URL.createObjectURL(new Blob([b], { type: "audio/mpeg" }));
        setUrl(u);
      })
      .catch((e) => live && setErr(String(e)));
    return () => {
      live = false;
      if (u) URL.revokeObjectURL(u);
    };
  }, [path]);
  if (err) return <p className="vfx-err small">Can't play this sound: {err}</p>;
  if (!url) return <p className="muted small">Reading the sound…</p>;
  return <audio className="pv-audio" src={url} controls autoPlay={false} />;
}

type State =
  | { kind: "idle" }
  | { kind: "loading" }
  | { kind: "texture"; data: TexturePreview }
  | { kind: "error"; msg: string };

type Props = {
  path: string;
  ext: string;
  wide: boolean;
  onToggleWide: () => void;
};

/** What the picked file looks or sounds like. */
export default function Preview({ path, ext, wide, onToggleWide }: Props) {
  const [state, setState] = useState<State>({ kind: "idle" });

  useEffect(() => {
    if (ext !== "vtex_c" && ext !== "vmat_c") {
      setState({ kind: "idle" });
      return;
    }
    let cancelled = false; // ignore results of a file the user already left
    setState({ kind: "loading" });
    call("preview_texture", { path })
      .then((data) => !cancelled && setState({ kind: "texture", data }))
      .catch((e) => !cancelled && setState({ kind: "error", msg: String(e) }));
    return () => {
      cancelled = true;
    };
  }, [path, ext]);

  // Build the model in the background as soon as it's picked, so the viewer opens at once.
  useEffect(() => {
    if (ext === "vmdl_c") call("model_prepare", { path }).catch(() => {});
  }, [path, ext]);

  const grow = (
    <button className="icon-btn pv-expand" onClick={onToggleWide} title={wide ? "Smaller" : "Larger"} aria-label={wide ? "Smaller" : "Larger"}>
      {wide ? <Minimize2 size={15} /> : <Maximize2 size={15} />}
    </button>
  );
  if (ext === "vsnd_c") return <SoundInline path={path} />;
  if (ext === "vmdl_c")
    return (
      <div className="pv-model">
        <ModelInline path={path} wide={wide} after={grow} />
      </div>
    );
  switch (state.kind) {
    case "idle": {
      const k = fileKind(ext);
      return (
        <div className="insp-pic pv-none">
          <k.icon size={34} strokeWidth={1.4} />
          <span>{ext === "vpcf_c" ? "Open the Effects page to play it, or Recolor to change its colors." : `There is no preview of .${ext || "?"} files.`}</span>
        </div>
      );
    }
    case "loading":
      return (
        <div className="insp-pic pv-none" role="status">
          <Loader2 size={20} className="spin" />
        </div>
      );
    case "error":
      return <p className="vfx-err small">No preview: {state.msg}</p>;
    case "texture": {
      const d = state.data;
      return (
        <div>
          <div className="insp-pic">
            <img src={d.data_url} alt="" />
            {grow}
          </div>
          <p className="muted small">
            {d.source_width}×{d.source_height}
          </p>
        </div>
      );
    }
  }
}
