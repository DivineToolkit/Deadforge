import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { fetchOpening } from "../lib/backend";
import type { BoneConstraint, TexturePreview } from "../types";
import { Bone, Clapperboard, Layers, Maximize2, Minimize2, Triangle } from "lucide-react";
import ModelPreview from "./ModelPreview";

type Summary = { stats: { triangles: number; bones: number; clips: number }; materials: unknown[]; constraints?: BoneConstraint[] };

/** The model in 3D inline, with its numbers. */
function ModelInline({ path }: { path: string }) {
  const [sum, setSum] = useState<Summary | null>(null);
  useEffect(() => {
    let live = true;
    invoke<Summary>("model_preview", { path }).then((s) => live && setSum(s), () => {});
    return () => {
      live = false;
    };
  }, [path]);
  return (
    <>
      <ModelPreview
        id={path}
        load={() => invoke<ArrayBuffer>("model_preview_glb", { path })}
        opening={() => fetchOpening(path)}
        constraints={sum?.constraints}
        height={280}
      />
      {sum && (
        <div className="ex2-stats">
          <span>
            <Triangle size={13} /> {sum.stats.triangles.toLocaleString()}
          </span>
          <span>
            <Bone size={13} /> {sum.stats.bones} bones
          </span>
          <span>
            <Layers size={13} /> {sum.materials.length} mat.
          </span>
          <span>
            <Clapperboard size={13} /> {sum.stats.clips} anims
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
    invoke<ArrayBuffer>("voice_audio", { clip: path })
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
  if (!url) return <p className="muted small">Decoding…</p>;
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

/** Preview for the focused file: textures inline; models open in their own window. */
export default function Preview({ path, ext, wide, onToggleWide }: Props) {
  const [state, setState] = useState<State>({ kind: "idle" });
  const [openErr, setOpenErr] = useState("");

  useEffect(() => {
    setOpenErr("");
    if (ext !== "vtex_c" && ext !== "vmat_c") {
      setState({ kind: "idle" });
      return;
    }
    let cancelled = false; // ignore results of a file the user already left
    setState({ kind: "loading" });
    invoke<TexturePreview>("preview_texture", { path })
      .then((data) => !cancelled && setState({ kind: "texture", data }))
      .catch((e) => !cancelled && setState({ kind: "error", msg: String(e) }));
    return () => {
      cancelled = true;
    };
  }, [path, ext]);

  // Build the model in the background as soon as it's picked, so the viewer opens at once.
  useEffect(() => {
    if (ext === "vmdl_c") invoke("model_prepare", { path }).catch(() => {});
  }, [path, ext]);

  if (ext === "vsnd_c") return <SoundInline path={path} />;
  if (ext === "vmdl_c") {
    return (
      <div className="pv-model">
        <ModelInline path={path} />
        <button
          className="primary"
          onClick={() => invoke("open_viewer_window", { path }).catch((e) => setOpenErr(String(e)))}
        >
          <Maximize2 size={14} /> Open full viewer with animations
        </button>
        {openErr && <p className="vfx-err small">{openErr}</p>}
      </div>
    );
  }

  switch (state.kind) {
    case "idle":
      return (
        <p className="muted small pv-none">
          {ext === "vpcf_c"
            ? "This is a particle effect. Open the Recolor page to play it and change its colors."
            : ext === "vsnd_c"
              ? "This is a sound. The Voicelines page plays and replaces voice lines."
              : `No preview for .${ext || "?"} files yet.`}
        </p>
      );
    case "loading":
      return <p className="muted small">Decoding…</p>;
    case "error":
      return <p className="vfx-err small">Preview failed: {state.msg}</p>;
    case "texture": {
      const d = state.data;
      return (
        <div>
          <div className="checker">
            <img src={d.data_url} alt={path} />
            <button className="pv-expand" onClick={onToggleWide} title={wide ? "Shrink" : "Make the preview bigger"}>
              {wide ? <Minimize2 size={14} /> : <Maximize2 size={14} />}
            </button>
          </div>
          <p className="muted small pv-dims">
            {d.source_width}×{d.source_height}
            {(d.width !== d.source_width || d.height !== d.source_height) &&
              ` (preview ${d.width}×${d.height})`}
          </p>
        </div>
      );
    }
  }
}
