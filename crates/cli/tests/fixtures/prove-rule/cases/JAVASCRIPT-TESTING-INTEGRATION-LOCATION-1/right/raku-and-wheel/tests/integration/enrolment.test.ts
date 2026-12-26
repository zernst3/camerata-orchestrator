import { describe, expect, vi } from "vitest";

import { enrol } from "../../src/workshops.js";
import { itWithDatabase as it } from "./database.js";

vi.setConfig({ testTimeout: 60_000 });

describe("enrolment", () => {
  it("takes seats until the workshop is full", async ({ pool }) => {
    expect(await enrol(pool, "glaze-basics", "Ines", 3)).toBe(true);
    expect(await enrol(pool, "glaze-basics", "Tomasz", 2)).toBe(false);
    expect(await enrol(pool, "glaze-basics", "Aoife", 1)).toBe(true);
  });

  it("gives the last seat to one of two guests who ask together", async ({ pool }) => {
    await enrol(pool, "glaze-basics", "Ines", 3);

    const answers = await Promise.all([
      enrol(pool, "glaze-basics", "Tomasz", 1),
      enrol(pool, "glaze-basics", "Aoife", 1),
    ]);

    expect(answers.filter(Boolean)).toHaveLength(1);
  });

  it("refuses a second enrolment under the same name", async ({ pool }) => {
    await enrol(pool, "raku-evening", "Ines", 1);

    await expect(enrol(pool, "raku-evening", "Ines", 1)).rejects.toThrow(/duplicate key/);
  });

  it("takes nobody into a workshop that isn't there", async ({ pool }) => {
    expect(await enrol(pool, "sgraffito", "Ines", 1)).toBe(false);
  });
});

describe("the waitlist", () => {
  it("keeps the order in which people asked", async ({ waitlist }) => {
    await waitlist.join("raku-evening", "Ines", 1);
    await waitlist.join("raku-evening", "Tomasz", 2);
    await waitlist.join("raku-evening", "Ines", 3);

    expect(await waitlist.list("raku-evening")).toEqual([
      { guest: "Ines", seats: 3 },
      { guest: "Tomasz", seats: 2 },
    ]);
  });

  it("says whether somebody was taken off", async ({ waitlist }) => {
    await waitlist.join("glaze-basics", "Tomasz", 2);

    expect(await waitlist.leave("glaze-basics", "Tomasz")).toBe(true);
    expect(await waitlist.leave("glaze-basics", "Tomasz")).toBe(false);
  });
});
