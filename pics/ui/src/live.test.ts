import { describe, expect, it } from "vitest";
import { createLive } from "./live";

const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));

describe("aperçus en direct", () => {
  it("saute les valeurs intermédiaires mais jamais la dernière", async () => {
    const live = createLive();
    const seen: number[] = [];
    for (let i = 0; i < 10; i++) void live.push(async () => (await wait(3), void seen.push(i)));
    await live.settled();
    expect(seen).toEqual([0, 9]);
  });
  it("continue après une erreur", async () => {
    const live = createLive();
    await live.push(() => Promise.reject(new Error("non")));
    let ok = false;
    await live.push(async () => void (ok = true));
    expect(ok).toBe(true);
  });
});
