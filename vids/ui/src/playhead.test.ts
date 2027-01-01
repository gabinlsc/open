import { afterEach, expect, it, vi } from "vitest";
import { head, setHead, setSpeed } from "./playhead";

afterEach(() => vi.restoreAllMocks());

it("the head stays on whole ticks, even while playing", () => {
  const now = vi.spyOn(performance, "now").mockReturnValue(0);
  setHead("program", 1000.4);
  expect(head()).toBe(1000);
  setSpeed("program", 1);
  now.mockReturnValue(16.7);
  expect(Number.isInteger(head())).toBe(true);
  expect(head()).toBeGreaterThan(1000);
});
