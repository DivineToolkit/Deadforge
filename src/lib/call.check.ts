// What `call` must refuse. Nothing imports this: `tsc` reads it, and fails when one of these is taken.
import { call } from "./call";

export const refused = [
  // @ts-expect-error a missing argument
  () => call("model_open", {}),
  // @ts-expect-error a missing argument, with a reply type written by hand
  () => call<string>("model_open", {}),
  // @ts-expect-error an argument by another name
  () => call<string>("model_open", { file: "a" }),
  // @ts-expect-error null for a text
  () => call<string>("library_reveal", { dir: null, id: "a" }),
  // @ts-expect-error a command that is not there
  () => call<string>("no_such_command"),
  // @ts-expect-error bytes without their headers
  () => call("sounds_add", new ArrayBuffer(1)),
];

export const taken = [() => call<string>("model_open", { path: "a" }), () => call<string>("cache_info"), () => call("undo")];
