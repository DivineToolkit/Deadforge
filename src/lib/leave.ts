// What happens to unsaved changes before the mod they belong to is closed.

/** `go` = nothing is lost, `discard` = the creator gives the changes up, `stay` = do not leave. */
export type Leave = "go" | "discard" | "stay";

type Steps = {
  unsaved: () => Promise<boolean>;
  ask: () => Promise<string | null>;
  /** Throws when the changes could not be saved: then nothing is closed. */
  save: () => Promise<unknown>;
};

export async function decideLeave(s: Steps): Promise<Leave> {
  if (!(await s.unsaved())) return "go";
  const answer = await s.ask();
  if (answer === "save") {
    await s.save();
    return "go";
  }
  return answer === "discard" ? "discard" : "stay";
}
