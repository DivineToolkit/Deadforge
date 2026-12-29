// Counts what `effect::census::every_effect_of_the_game` wrote as the Effects page counts it:
// `node --experimental-strip-types effect-census.mjs census.jsonl [grades.json]`. The second file gets the grade of each effect.
import { createReadStream, writeFileSync } from "node:fs";
import { createInterface } from "node:readline";
import { countGrades } from "../src/effects/grades.ts";
import { countUnnamed, withoutTests } from "../src/effects/list.ts";
import { verdict } from "../src/effects/remarks.ts";

const [file, out] = process.argv.slice(2);
const [grades, homes, known] = [new Map(), {}, new Map()];
let abilities;
for await (const line of createInterface({ input: createReadStream(file) })) {
  const said = JSON.parse(line);
  if (!abilities) abilities = said;
  else {
    grades.set(said.path, said.members ? verdict(said, false) : "shut");
    homes[said.path] = said.home;
    known.set(said.path, { unnamed: said.unnamed });
  }
}
const all = [...grades.keys()];
const listed = withoutTests(all.map((path) => ({ path, mod: false })), new Set(abilities.flatMap((a) => a.effects))).map((f) => f.path);
const seen = new Set(listed);
const hidden = all.filter((p) => !seen.has(p));
console.log(JSON.stringify({ all: countGrades(all, grades), listed: countGrades(listed, grades), hidden: countGrades(hidden, grades), unnamed: { all: countUnnamed(all, known), listed: countUnnamed(listed, known), hidden: countUnnamed(hidden, known) } }, null, 1));
if (out) writeFileSync(out, JSON.stringify(Object.fromEntries(all.map((p) => [p, [grades.get(p), homes[p]]]))));
