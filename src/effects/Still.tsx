import { useState } from "react";
import { useClip, useStill } from "./stills";

type Props = {
  path: string | null;
  /** Plays all the time, or while `over` says so; without either while the pointer is on it. */
  moving?: "always" | "over";
  over?: boolean;
  className?: string;
};

/** A small picture of an effect that plays; an empty frame while there is none. */
export default function Still({ path, moving, over = false, className = "" }: Props) {
  const [here, setHere] = useState(false);
  const url = useStill(path);
  // Only what has a still picture has a moving one.
  const plays = moving === "always" || (moving === "over" ? over : here);
  const clip = useClip(url && plays ? path : null);
  return (
    <span className={`efx-still ${className}${url === undefined && path ? " wait" : ""}`} onPointerEnter={() => setHere(true)} onPointerLeave={() => setHere(false)}>
      {clip ? (
        <i className="efx-clip" style={{ backgroundImage: `url("${clip.url}")`, backgroundSize: `${clip.count * 100}% 100%`, animationDuration: `${clip.seconds}s`, animationTimingFunction: `steps(${clip.count}, jump-none)` }} />
      ) : (
        url && <img src={url} alt="" />
      )}
      {url === null && <span className="efx-nothing">nothing to see alone</span>}
    </span>
  );
}
