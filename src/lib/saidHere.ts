// A page that says itself how its jobs end: the strip keeps the row until the page has been on screen.
import { useEffect, useMemo, useRef, useState } from "react";
import { blame, hold, noted, release, wasCancelled } from "./jobs.ts";

type End = { kind: string; how: "cancelled" | "failed"; e: unknown };

/** `ended` takes the error of a job's command; `forget` is for a message taken off the page unread. */
export function useSaidHere(onScreen: boolean) {
  const [ends, setEnds] = useState<End[]>([]);
  const mounted = useRef(true);
  const kinds = useRef(new Set<string>()).current;
  // A page that is gone says nothing more: its rows go after their usual time.
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
      release([...kinds]);
    };
  }, [kinds]);
  useEffect(() => {
    if (!onScreen || !ends.length) return;
    for (const x of ends) noted(x.kind, x.how, x.e);
    setEnds([]);
  }, [onScreen, ends]);
  return useMemo(
    () => ({
      ended(kind: string, e: unknown) {
        const how = wasCancelled(e) ? "cancelled" : "failed";
        if (how === "failed") blame(kind, e);
        if (!mounted.current) return;
        kinds.add(kind);
        hold(kind, how, e);
        setEnds((all) => [...all, { kind, how, e }]);
      },
      forget(...dropped: string[]) {
        release(dropped);
        setEnds((all) => (all.some((x) => dropped.includes(x.kind)) ? all.filter((x) => !dropped.includes(x.kind)) : all));
      },
    }),
    [kinds],
  );
}
