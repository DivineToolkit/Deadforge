// The keyboard in a dialog: Tab stays in it, and what had the keyboard before gets it back.
import { useEffect, useRef } from "react";

const DIALOGS = ".ask-dim [role=dialog], .ask-dim [role=alertdialog], .vw-big, .gc-ask, .tour-card";
const STOPS = "button, input, select, textarea, a[href], summary, [tabindex]";

/** What Tab goes to next in a dialog with these stops; null where the browser does it right. */
export const nextStop = (stops: number, at: number, back: boolean): number | null => (!stops ? null : at < 0 ? (back ? stops - 1 : 0) : back && at === 0 ? stops - 1 : !back && at === stops - 1 ? 0 : null);

/** Keeps Tab in the dialog that is open, on top of the page behind it. */
export function holdTab() {
  window.addEventListener(
    "keydown",
    (e) => {
      if (e.key !== "Tab" || e.ctrlKey || e.altKey || e.metaKey) return;
      const open = [...document.querySelectorAll<HTMLElement>(DIALOGS)].filter((d) => d.getClientRects().length).pop();
      if (!open) return;
      const stops = [...open.querySelectorAll<HTMLElement>(STOPS)].filter((x) => x.tabIndex >= 0 && !x.matches(":disabled") && x.getClientRects().length);
      const to = nextStop(stops.length, stops.indexOf(document.activeElement as HTMLElement), e.shiftKey);
      if (to === null) return;
      e.preventDefault();
      stops[to].focus();
    },
    true,
  );
}

/** For a dialog: when it closes, the keyboard goes back to where it was. */
export function useFocusBack() {
  const before = useRef(document.activeElement);
  useEffect(
    () => () => {
      const was = before.current;
      if (document.activeElement === document.body && was instanceof HTMLElement && was.isConnected) was.focus({ preventScroll: true });
    },
    [],
  );
}
