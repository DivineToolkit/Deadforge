import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { whyEmpty } from "../src/lib/voiceEmpty.ts";

const label = (h) => h[0].toUpperCase() + h.slice(1);
const why = (seen) => whyEmpty({ scope: null, detected: [], total: 0, filtered: false, ...seen }, label);

test("a voice mod whose only hero was taken off is not called empty, and offers that hero again", () => {
  const got = why({ scope: [], detected: ["violet"] });
  assert.deepEqual(got, { text: "No hero is picked, so no lines are shown. Your mod has files of Violet.", button: "Show Violet", act: "scope" });
  // Other filters do not hide the reason.
  assert.deepEqual(why({ scope: [], detected: ["violet"], filtered: true }), got);
  assert.equal(why({ scope: [], detected: ["a", "b", "c", "d"] }).button, "Show 4 voices");
});

test("a mod with nothing of a voice is told so, with no filter to clear", () => {
  assert.deepEqual(why({ scope: [] }), { text: "Your mod has no voicelines yet. Pick whose lines to change." });
  assert.deepEqual(why({ scope: ["violet"] }), { text: "There are no voicelines of Violet." });
  assert.deepEqual(why({}), { text: "There are no voicelines in this VPK." });
});

test("filters that hide every line say how many and can be cleared", () => {
  assert.deepEqual(why({ scope: ["violet"], detected: ["violet"], total: 12, filtered: true }), { text: "Nothing matches these filters. They hide 12 lines.", button: "Clear all filters", act: "filters" });
  assert.deepEqual(why({ total: 1 }), { text: "The only line here has no audio.", button: "Show lines without audio", act: "silent" });
});

test("the page says it in both views and does what the button offers", () => {
  const page = readFileSync(new URL("../src/pages/Voicelines.tsx", import.meta.url), "utf8");
  assert.equal(page.split("emptyList()").length, 3);
  assert.match(page, /why\.act === "scope"\) void setScope\(info!\.detected\);\s+else if \(why\.act === "filters"\) setFilter\(EMPTY\);\s+else set\(\{ only_with_clips: false \}\);/);
  assert.match(page, /info\.detected\.length \? "No hero is picked\." : "Your mod has no voicelines yet\."/);
});
