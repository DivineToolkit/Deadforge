import { useState } from "react";
import { ImageOff } from "lucide-react";
import { stillFailed, useClip, useStill } from "./stills";

type Props = {
  path: string | null;
  /** Plays all the time, or while `over` says so; without either while the pointer is on it. */
  moving?: "always" | "over";
  over?: boolean;
  className?: string;
};

/** Small frames have no room for the words. */
const Nothing = ({ text }: { text: string }) => (
  <span className="efx-nothing" title={text}>
    <ImageOff size={16} />
    <span>{text}</span>
  </span>
);

/** A picture that is there already, in the same frame. */
export const Picture = ({ url, className = "" }: { url: string | null; className?: string }) => (
  <span className={`efx-still ${className}`}>{url ? <img src={url} alt="" /> : <Nothing text="No picture" />}</span>
);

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
      {url === null && <Nothing text={stillFailed(path) ? "No picture could be made" : "Nothing to see alone"} />}
    </span>
  );
}
