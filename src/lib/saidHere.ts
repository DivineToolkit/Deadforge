// A page that says itself how its jobs end: the strip keeps the row while the page is not on screen.
import { useEffect, useMemo, useState } from "react";
import { blame, noted, wasCancelled } from "./jobs.ts";

type End = { kind: string; how: "cancelled" | "failed"; e: unknown };

/** `ended` takes the error of a job's command; `forget` is for a message taken off the page unread. */
export function useSaidHere(onScreen: boolean) {
  const [ends, setEnds] = useState<End[]>([]);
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
        setEnds((all) => [...all, { kind, how, e }]);
      },
      forget(...kinds: string[]) {
        setEnds((all) => (all.some((x) => kinds.includes(x.kind)) ? all.filter((x) => !kinds.includes(x.kind)) : all));
      },
    }),
    [],
  );
}
