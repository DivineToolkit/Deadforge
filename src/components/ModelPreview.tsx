import { lazy, Suspense, useEffect, useState, type ReactNode } from "react";
import { Box, Loader2, PersonStanding } from "lucide-react";
import type { BoneConstraint, ClipInfo } from "../types";
import type { ViewerHandle } from "./ModelViewer";

// three.js is big: only load it once a model preview is on screen.
const ModelViewer = lazy(() => import("./ModelViewer"));

type Clip = { info: ClipInfo; glb: ArrayBuffer };
type Props = {
  id: string;
  load: () => Promise<ArrayBuffer>;
  /** The clip to stand the model in; without one it stays in its rest pose. */
  opening?: () => Promise<Clip | null>;
  constraints?: BoneConstraint[];
  height?: number | string;
  /** One more button on the picture. */
  after?: ReactNode;
  /** The model alone, as part of a picture. */
  stage?: boolean;
};

/** An inline, lit 3D view of one model. `load` fetches its .glb; `id` says when to fetch again. */
export default function ModelPreview({ id, load, opening, constraints, height = 320, after, stage }: Props) {
  const [viewer, setViewer] = useState<ViewerHandle | null>(null);
  const [clip, setClip] = useState<Clip | null>(null);
  // Undefined until the creator picks a pose.
  const [rest, setRest] = useState<boolean>();
  const [glb, setGlb] = useState<ArrayBuffer | null>(null);
  const [err, setErr] = useState("");
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    let live = true;
    setErr("");
    setBusy(true);
    setClip(null);
    setRest((r) => r || undefined);
    load()
      .then((b) => {
        if (!live) return;
        setGlb(b);
        // A clip that does not read leaves the rest pose.
        opening?.().then((c) => live && setClip(c), () => {});
      })
      .catch((e) => live && (setErr(String(e)), setGlb(null)))
      .finally(() => live && setBusy(false));
    return () => {
      live = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [id]);

  useEffect(() => {
    if (!viewer || !clip) return;
    if (rest) viewer.bindPose();
    else viewer.playClip(clip.glb, { loop: !!clip.info.looping, frame: rest === undefined }).catch(() => {});
  }, [viewer, clip, rest]);

  if (stage)
    return (
      <div className="mp stage">
        {glb && !err && (
          <Suspense fallback={null}>
            <ModelViewer ref={setViewer} glb={glb} constraints={constraints} stage />
          </Suspense>
        )}
        {busy && (
          <div className="mp-busy">
            <Loader2 size={20} className="spin" />
          </div>
        )}
      </div>
    );
  return (
    <div className="mp" style={{ height }}>
      {glb && (
        <Suspense fallback={null}>
          <ModelViewer
            ref={setViewer}
            glb={glb}
            constraints={constraints}
            after={after}
            bar={
              clip && (
                <button className="icon-btn" aria-pressed={!!rest} aria-label="Rest pose" title="Rest pose: without an animation, as the model was made" onClick={() => setRest(!rest)}>
                  <PersonStanding size={16} />
                </button>
              )
            }
          />
        </Suspense>
      )}
      {busy && (
        <div className="mp-busy">
          <Loader2 size={22} className="spin" />
          <span>Building the model…</span>
        </div>
      )}
      {!busy && err && (
        <div className="mp-busy bad">
          <Box size={22} />
          <span>{err}</span>
        </div>
      )}
    </div>
  );
}
