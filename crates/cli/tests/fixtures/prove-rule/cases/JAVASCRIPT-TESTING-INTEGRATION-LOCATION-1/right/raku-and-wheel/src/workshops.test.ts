import { describe, expect, test } from "vitest";

import { MemoryWaitlist, nextUp, type Waitlist } from "./workshops.js";

const it = test.extend<{ waitlist: Waitlist }>({
  waitlist: async ({}, use) => use(new MemoryWaitlist()),
});

describe("the waitlist", () => {
  it("keeps the order in which people asked", async ({ waitlist }) => {
    await waitlist.join("raku-evening", "Ines", 1);
    await waitlist.join("raku-evening", "Tomasz", 2);
    await waitlist.join("raku-evening", "Aoife", 1);

    const waiting = await waitlist.list("raku-evening");

    expect(waiting.map((party) => party.guest)).toEqual(["Ines", "Tomasz", "Aoife"]);
  });

  it("leaves a guest who asks again in the same place", async ({ waitlist }) => {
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
    expect(await waitlist.list("glaze-basics")).toEqual([]);
  });

  it("keeps the workshops apart", async ({ waitlist }) => {
    await waitlist.join("glaze-basics", "Aoife", 1);
    await waitlist.join("raku-evening", "Ines", 1);

    expect(await waitlist.list("glaze-basics")).toEqual([{ guest: "Aoife", seats: 1 }]);
  });
});

describe("nextUp", () => {
  const waiting = [
    { guest: "Ines", seats: 1 },
    { guest: "Tomasz", seats: 3 },
    { guest: "Aoife", seats: 1 },
  ];

  test("invites everybody when there is room", () => {
    expect(nextUp(waiting, 5)).toEqual(waiting);
  });

  test("lets a small party go ahead of one that doesn't fit", () => {
    expect(nextUp(waiting, 2).map((party) => party.guest)).toEqual(["Ines", "Aoife"]);
  });

  test("invites nobody to a full workshop", () => {
    expect(nextUp(waiting, 0)).toEqual([]);
  });
});
