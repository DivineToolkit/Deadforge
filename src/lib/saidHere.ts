// A page that says itself how its jobs end: the strip keeps the row until the page has been on screen.
import { useEffect, useMemo, useRef, useState } from "react";
import { blame, hold, noted, release, wasCancelled } from "./jobs.ts";

type End = { kind: string; how: "cancelled" | "failed"; e: unknown };

/** `ended` takes the error of a job's command; `forget` and `showing` are for a message taken off the page unread. */
export function useSaidHere(onScreen: boolean) {
  const [ends, setEnds] = useState<End[]>([]);
  const mounted = useRef(true);
  // The ends whose rows this part holds, and no other part's.
  const held = useRef<End[]>([]);
  // A page that is gone says nothing more: its rows go after their usual time.
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
      release(held.current);
    };
  }, []);
  useEffect(() => {
    if (!onScreen || !ends.length) return;
    for (const x of ends) noted(x.kind, x.how, x.e);
    held.current = held.current.filter((x) => !ends.includes(x));
    setEnds([]);
  }, [onScreen, ends]);
  return useMemo(() => {
    const drop = (which: (x: End) => boolean) => {
      const gone = held.current.filter(which);
      if (!gone.length) return;
      release(gone);
      held.current = held.current.filter((x) => !gone.includes(x));
      setEnds((all) => all.filter((x) => !gone.includes(x)));
    };
    return {
      ended(kind: string, e: unknown) {
        const how = wasCancelled(e) ? "cancelled" : "failed";
        if (how === "failed") blame(kind, e);
        if (!mounted.current) return;
        const end = { kind, how, e } as const;
        held.current.push(end);
        hold(kind, how, e);
        setEnds((all) => [...all, end]);
      },
      forget: (...kinds: string[]) => drop((x) => kinds.includes(x.kind)),
      /** `message` is what the page shows now: an error of `kind` that is no longer in it was taken off. */
      showing: (kind: string, message: string | null | undefined) => drop((x) => x.kind === kind && !message?.includes(String(x.e))),
    };
  }, []);
}
