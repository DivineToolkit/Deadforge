// How pages call the backend. Commands that change the mod's edits go through `editCall` instead.
import { invoke, type InvokeArgs, type InvokeOptions } from "@tauri-apps/api/core";
import type { Commands, RawBody } from "./commands.gen.ts";
import { toast } from "./toast.ts";
import { plain, plainReply, QUIET } from "./plain.ts";

type Args<K extends keyof Commands> = Commands[K]["args"];
export type Reply<K extends keyof Commands> = Commands[K]["reply"];

/** What a command takes: bytes come with headers, and arguments may be left out when none is needed. */
type Given<K extends keyof Commands> = Args<K> extends RawBody
  ? [body: Args<K>, options: InvokeOptions]
  : {} extends Args<K>
    ? [args?: Args<K>, options?: InvokeOptions]
    : [args: Args<K>, options?: InvokeOptions];

/** Every name with what goes with it. */
type Any = { [K in keyof Commands]: [name: K, ...given: Given<K>] }[keyof Commands];

export interface Call {
  <K extends keyof Commands>(name: K, ...given: Given<K>): Promise<Reply<K>>;
  /** With a reply type written by hand. */
  <T>(...given: Any): Promise<NoInfer<T>>;
  // The page has the places of a control point as a list, not as three.
  <T>(name: "effect_open" | "effect_open_together", args: InvokeArgs): Promise<NoInfer<T>>;
  /** For a wrapper, which hands on whatever it was given. */
  <T>(name: string, args: InvokeArgs | undefined, options: InvokeOptions | undefined): Promise<NoInfer<T>>;
}

/** A failed backend call. As text it is exactly what the backend said. */
export class CallError extends Error {
  readonly kind: string | null;
  /** Of the job that failed, when the command was one. */
  readonly job: number | null;
  constructor(message: string, kind: string | null = null, job: number | null = null) {
    super(message);
    this.name = "CallError";
    this.kind = kind;
    this.job = job;
  }
  override toString() {
    return this.message;
  }
}

function failure(e: unknown): unknown {
  if (typeof e === "string") return new CallError(plain(e));
  if (e instanceof Error || typeof e !== "object" || e === null) return e;
  const { message, kind, job, said } = e as { message?: unknown; kind?: unknown; job?: unknown; said?: unknown };
  // A refusal of the effects is handed on as it is, but for its words.
  if (typeof said === "string") return plain(said) === said ? e : { ...e, said: plain(said) };
  return typeof message === "string" ? new CallError(plain(message), typeof kind === "string" ? kind : null, typeof job === "number" ? job : null) : e;
}

/** `run`, failing with a `CallError`. */
export function through(run: typeof invoke): Call {
  return async <T>(name: string, args?: InvokeArgs, options?: InvokeOptions): Promise<T> => {
    try {
      // No trailing arguments that the caller did not give.
      const reply = await (options ? run<T>(name, args, options) : args !== undefined ? run<T>(name, args) : run<T>(name));
      return QUIET.has(name) ? reply : plainReply(reply);
    } catch (e) {
      throw failure(e);
    }
  };
}

export const call = through(invoke);

/** Shows an error at the bottom of the window, after `what` went wrong if given. */
export const showError = (e: unknown, what?: string) => toast(what ? `${what}: ${e}` : String(e));
