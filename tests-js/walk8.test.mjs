import test from "node:test";
import assert from "node:assert/strict";
import { shortPath } from "../src/lib/shortPath.ts";

test("a long path is cut in its middle", () => {
  assert.equal(shortPath("C:\\mods\\my_dir.vpk"), "C:\\mods\\my_dir.vpk");
  const long = "C:\\Program Files (x86)\\Steam\\steamapps\\common\\Deadlock\\game\\citadel\\pak01_dir.vpk";
  assert.equal(shortPath(long), "C:\\…\\game\\citadel\\pak01_dir.vpk");
  assert.equal(shortPath("/home/someone/a/very/long/way/down/to/pak01_dir.vpk", 24), "/…/down/to/pak01_dir.vpk");
  // The name of the file is never cut.
  assert.equal(shortPath("C:\\a\\" + "x".repeat(50) + ".vpk"), "C:\\…\\" + "x".repeat(50) + ".vpk");
});
