import test from "node:test";
import assert from "node:assert/strict";
import { fmtSize } from "../src/components/fileTypes.ts";

test("sizes use the unit that keeps them short", () => {
  const M = 1024 * 1024;
  assert.deepEqual([0, 1023, 1536, 5 * M, 1023 * M, 1024 * M, 33195.4 * M].map(fmtSize), ["0 B", "1023 B", "1.5 KB", "5.0 MB", "1023.0 MB", "1.0 GB", "32.4 GB"]);
});
