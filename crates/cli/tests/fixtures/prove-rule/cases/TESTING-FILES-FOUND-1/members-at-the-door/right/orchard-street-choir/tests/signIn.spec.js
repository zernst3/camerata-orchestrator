"use strict";

const { hashPassword, signIn } = require("../src/members");

const NOW = new Date("2026-09-14T19:00:00Z");
const PASSWORD = "four crows on a gate";

/** The members in memory, with the same three functions as the ones on the database. */
function storeWith(member) {
  const tries = [];
  return {
    memberByEmail: async (email) => (email === member.email ? member : undefined),
    countTry: async (email) => tries.push(email),
    forgetTries: async () => {
      tries.length = 0;
    },
  };
}

describe("signIn", () => {
  let member;

  beforeAll(async () => {
    member = {
      id: "m-31",
      email: "odile@orchardstreet.example",
      password: await hashPassword(PASSWORD),
      leftOn: null,
    };
  });

  test("lets a member in, however the address was typed", async () => {
    const id = await signIn(storeWith(member), " Odile@orchardstreet.example", PASSWORD, NOW);

    expect(id).toBe("m-31");
  });

  test("refuses a wrong password", async () => {
    const id = await signIn(storeWith(member), member.email, "four crows on a fence", NOW);

    expect(id).toBeNull();
  });

  test("refuses an address nobody has", async () => {
    const id = await signIn(storeWith(member), "hugo@orchardstreet.example", PASSWORD, NOW);

    expect(id).toBeNull();
  });

  test("refuses somebody who has left the choir", async () => {
    const store = storeWith({ ...member, leftOn: "2026-06-30" });

    expect(await signIn(store, member.email, PASSWORD, NOW)).toBeNull();
  });

  test("refuses the right password after five wrong ones", async () => {
    const store = storeWith(member);
    for (let n = 0; n < 5; n += 1) {
      await signIn(store, member.email, "four crows on a fence", NOW);
    }

    expect(await signIn(store, member.email, PASSWORD, NOW)).toBeNull();
  });
});
