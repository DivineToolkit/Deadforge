import { toast } from "./toast.ts";

/** Puts `text` on the clipboard and says so. */
export const copyText = (text: string) =>
  navigator.clipboard.writeText(text).then(
    () => toast("Copied"),
    () => toast("Could not copy. Click into the window and try again."),
  );
