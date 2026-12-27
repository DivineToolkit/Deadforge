// How pages call the backend. Commands that change the mod's edits go through `editCall` instead.
import { invoke, type InvokeArgs, type InvokeOptions } from "@tauri-apps/api/core";
import { toast } from "./toast.ts";

/** A failed backend call. As text it is exactly what the backend said. */
export class CallError extends Error {
  readonly kind: string | null;
  constructor(message: string, kind: string | null = null) {
    super(message);
    this.name = "CallError";
    this.kind = kind;
  }
  override toString() {
    return this.message;
  }
}

function failure(e: unknown): unknown {
  if (typeof e === "string") return new CallError(e);
  if (e instanceof Error || typeof e !== "object" || e === null) return e;
  const { message, kind } = e as { message?: unknown; kind?: unknown };
  return typeof message === "string" ? new CallError(message, typeof kind === "string" ? kind : null) : e;
}

/** `run`, failing with a `CallError`. */
export function through(run: typeof invoke) {
  return async <T>(name: string, args?: InvokeArgs, options?: InvokeOptions): Promise<T> => {
    try {
      // No trailing arguments that the caller did not give.
      return await (options ? run<T>(name, args, options) : args !== undefined ? run<T>(name, args) : run<T>(name));
    } catch (e) {
      throw failure(e);
    }
  };
}

export const call = through(invoke);

/** Shows an error at the bottom of the window, after `what` went wrong if given. */
export const showError = (e: unknown, what?: string) => toast(what ? `${what}: ${e}` : String(e));
