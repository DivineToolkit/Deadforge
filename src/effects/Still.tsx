import { useStill } from "./stills";

/** A small picture of an effect; an empty frame while there is none. */
export default function Still({ path }: { path: string | null }) {
  const url = useStill(path);
  return <span className={"efx-still" + (url === undefined && path ? " wait" : "")}>{url && <img src={url} alt="" />}</span>;
}
