import { through } from "./call.ts";
import { invoke } from "./edits.ts";

/** `call` for pages that change the mod: each change is one undo step. */
export const editCall = through(invoke);
