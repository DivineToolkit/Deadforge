// A model playing one of its animations, with the controls under it.
import { lazy, Suspense, useEffect, useRef, useState, type ReactNode } from "react";
import { Box, Loader2, Pause, Play, Repeat } from "lucide-react";
import { call } from "../lib/call";
import { clipOf } from "../lib/backend";
import type { ClipInfo, SessionSummary } from "../types";
import type { PlayState, ViewerHandle } from "./ModelViewer";
import Popover from "./Popover";
import "../viewer/viewer.css";

// three.js is big: only loaded once a model is on screen.
const ModelViewer = lazy(() => import("./ModelViewer"));
const SPEEDS = [0.1, 0.25, 0.5, 1, 1.5];
const STILL: PlayState = { time: 0, duration: 0, playing: false };

type Props = {
  model: string;
  /** The animation's name as the model knows it; none stands in the rest pose. */
  clip: string | null;
  /** How the game plays it: over and over, or once. */
  loop?: boolean;
  /** Another number when the mod's animations are others. */
  version: number | string;
  active: boolean;
  /** Said over the picture. */
  note?: ReactNode;
  after?: ReactNode;
};

export default function ClipStage({ model, clip, loop, version, active, note, after }: Props) {
  const [viewer, setViewer] = useState<ViewerHandle | null>(null);
  const [glb, setGlb] = useState<ArrayBuffer | null>(null);
  const [sum, setSum] = useState<{ of: string; version: number | string; clips: ClipInfo[]; constraints: SessionSummary["constraints"] } | null>(null);
  const [fault, setFault] = useState("");
  const [why, setWhy] = useState("");
  const [ps, setPs] = useState<PlayState>(STILL);
  const [again, setAgain] = useState(true);
  const [speed, setSpeed] = useState(1);
  /** The camera has found the pose of this model once. */
  const framed = useRef("");
  const asked = useRef(0);

  useEffect(() => {
    let live = true;
    setGlb(null);
    setFault("");
    setPs(STILL);
    framed.current = "";
    call("model_preview_glb", { path: model }).then(
      (b) => live && setGlb(b),
      (e) => live && setFault(String(e)),
    );
    return () => void (live = false);
  }, [model]);
  useEffect(() => {
    let live = true;
    call("phys_clips", { path: model }).then(
      (s) => live && setSum({ of: model, version, clips: s.clips, constraints: (s as SessionSummary).constraints }),
      (e) => live && setWhy(`Its animations could not be read: ${e}`),
    );
    return () => void (live = false);
  }, [model, version]);

  useEffect(() => {
    if (!viewer || !glb || sum?.of !== model || sum.version !== version) return;
    const mine = ++asked.current;
    setWhy("");
    if (!clip) return void viewer.bindPose();
    const found = sum.clips.find((c) => c.name === clip);
    if (!found) return void setWhy("This animation does not come with this hero's model, so it cannot be shown here.");
    void (async () => {
      try {
        const { info, glb } = clipOf(await call("phys_clip_glb", { path: model, index: found.index }));
        if (mine !== asked.current) return;
        const over = loop ?? info.looping ?? true;
        setAgain(over);
        await viewer.playClip(glb, { loop: over, frame: framed.current !== model });
        framed.current = model;
      } catch (e) {
        if (mine === asked.current) setWhy(`It does not play: ${e}`);
      }
    })();
  }, [viewer, glb, sum, model, version, clip, loop]);

  // Nothing is drawn for a page that is not on the screen.
  const was = useRef(false);
  useEffect(() => {
    if (!viewer) return;
    if (active) {
      if (was.current) viewer.setPlaying(true);
      was.current = false;
    } else if (ps.playing) {
      was.current = true;
      viewer.setPlaying(false);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [active, viewer]);

  // The space bar plays and pauses, unless something is typed in or pressed.
  useEffect(() => {
    if (!viewer || !active) return;
    const key = (e: KeyboardEvent) => {
      const t = e.target as HTMLElement;
      if (e.key !== " " || e.ctrlKey || e.metaKey || e.altKey || t.closest?.("input, select, textarea, button:not([data-clip]), [role=dialog]")) return;
      e.preventDefault();
      viewer.setPlaying(!ps.playing);
    };
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  }, [viewer, active, ps.playing]);

  return (
    <div className="cs">
      {glb && (
        <Suspense fallback={null}>
          <ModelViewer ref={setViewer} glb={glb} constraints={sum?.of === model ? sum.constraints : undefined} onPlayState={setPs} after={after} />
        </Suspense>
      )}
      {!glb && (
        <div className={"mp-busy" + (fault ? " bad" : "")}>
          {fault ? <Box size={22} /> : <Loader2 size={22} className="spin" />}
          <span>{fault || "Building the model…"}</span>
        </div>
      )}
      <div className="vw-dock">
        {(why || note) && <div className={"vw-say" + (why ? " bad" : "")}>{why || note}</div>}
        {ps.duration > 0 && !why && (
          <div className="vw-play">
            <button className="icon-btn go" title={ps.playing ? "Pause (Space)" : "Play (Space)"} aria-label={ps.playing ? "Pause" : "Play"} onClick={() => viewer?.setPlaying(!ps.playing)}>
              {ps.playing ? <Pause size={17} /> : <Play size={17} />}
            </button>
            <input type="range" aria-label="Place in the animation" min={0} max={ps.duration} step={0.001} value={Math.min(ps.time, ps.duration)} onChange={(e) => viewer?.seek(+e.target.value)} />
            <span className="vw-time">
              {ps.time.toFixed(1)} / {ps.duration.toFixed(1)} s
            </span>
            <button className="icon-btn" aria-pressed={again} aria-label="Repeat" title="Repeat it here" onClick={() => (setAgain(!again), viewer?.setLoop(!again))}>
              <Repeat size={16} />
            </button>
            <Popover bare className="vw-speed" title="Speed" label={`${speed}×`} panel="vw-more">
              {(close) => (
                <div className="seg">
                  {SPEEDS.map((x) => (
                    <button key={x} className={x === speed ? "on" : ""} aria-pressed={x === speed} onClick={() => (setSpeed(x), viewer?.setSpeed(x), close())}>
                      {x}×
                    </button>
                  ))}
                </div>
              )}
            </Popover>
          </div>
        )}
      </div>
    </div>
  );
}
