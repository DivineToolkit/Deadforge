// Whose effects the Effects page says they are: `node --experimental-strip-types effect-heroes.mjs in.json` writes path -> name.
// `in.json`: the names shown, and what `effect_abilities` and `effect_list` answered.
import { readFileSync } from "node:fs";
import { effectFiles, effectHeroes, realHeroes, withoutTests } from "../src/effects/list.ts";
import { codeOf } from "../src/lib/heroCode.ts";

const old = JSON.parse(readFileSync(new URL("../src/lib/oldHeroes.json", import.meta.url), "utf8"));
const { names, abilities, list } = JSON.parse(readFileSync(process.argv[2], "utf8"));
const { heroOf, ownerOf } = effectHeroes(realHeroes(list.heroes), realHeroes(names), abilities, (x, n) => codeOf(x, n, old));
const named = new Set(abilities.flatMap((a) => a.effects));
const files = withoutTests(effectFiles(list, heroOf, ownerOf), named).filter((f) => f.hero);
process.stdout.write(JSON.stringify(Object.fromEntries(files.map((f) => [f.path, f.hero]))));
