import { expect, it } from "vitest";
import type { Media } from "../gen/Media";
import { shownRatio } from "./art";

it("a phone held upright gives upright thumbnails", () => {
  const phone = { video: { width: 720, height: 1280, turns: 1 } } as Media;
  expect(shownRatio(phone)).toBeCloseTo(9 / 16);
});
