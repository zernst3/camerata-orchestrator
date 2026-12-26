import { readFileSync } from "node:fs";

import {
  assertFails,
  assertSucceeds,
  initializeTestEnvironment,
  type RulesTestEnvironment,
} from "@firebase/rules-unit-testing";
import { deleteDoc, doc, getDoc, setDoc, Timestamp } from "firebase/firestore";
import { afterAll, beforeAll, beforeEach, describe, expect, test } from "vitest";

import { donationCents, problemWith, wording } from "../src/hours";

const now = new Date("2027-01-04T08:00:00Z");
const at = (time: string) => new Date(`2027-01-09T${time}:00Z`);

describe("the span of a booking", () => {
  test("three hours on Saturday can be booked", () => {
    expect(problemWith({ from: at("09:00"), to: at("12:00") }, now)).toBeNull();
  });

  test("a time that is over is refused", () => {
    const later = new Date("2027-01-10T08:00:00Z");
    expect(problemWith({ from: at("09:00"), to: at("12:00") }, later)).toMatch(/still to come/);
  });

  test("the bike comes back after it left, and within eight hours", () => {
    expect(problemWith({ from: at("12:00"), to: at("09:00") }, now)).toMatch(/after you take it/);
    expect(problemWith({ from: at("09:00"), to: at("17:00") }, now)).toBeNull();
    expect(problemWith({ from: at("09:00"), to: at("17:01") }, now)).toMatch(/8 hours/);
  });

  test("a field that was left empty is named", () => {
    expect(problemWith({ from: new Date(""), to: at("12:00") }, now)).toMatch(/both times/);
  });
});

describe("the donation", () => {
  test("each started hour counts", () => {
    expect(donationCents({ from: at("09:00"), to: at("10:30") })).toBe(400);
  });

  test("a long ride costs no more than five hours", () => {
    expect(donationCents({ from: at("09:00"), to: at("16:00") })).toBe(1000);
  });
});

test("the page shows the time of the town", () => {
  expect(wording({ from: at("09:00"), to: at("12:30") })).toBe("Sat 9 Jan, 10:00 to 13:30");
});

describe("who reaches a booking", () => {
  let house: RulesTestEnvironment;

  beforeAll(async () => {
    house = await initializeTestEnvironment({
      projectId: "demo-bramble",
      firestore: { rules: readFileSync("firestore.rules", "utf8") },
    });
  });

  beforeEach(async () => {
    await house.clearFirestore();
    await house.withSecurityRulesDisabled(async (all) => {
      await setDoc(doc(all.firestore(), "bikes/heron"), { name: "Heron", shed: "Mill Lane" });
      await setDoc(doc(all.firestore(), "bookings/first"), booking("ada"));
      await setDoc(doc(all.firestore(), "riders/ada"), { name: "Ada", phone: "030 555 0101" });
    });
  });

  afterAll(() => house.cleanup());

  function booking(riderId: string) {
    const from = Date.now() + 24 * 60 * 60 * 1000;
    return {
      riderId,
      bikeId: "heron",
      from: Timestamp.fromMillis(from),
      to: Timestamp.fromMillis(from + 2 * 60 * 60 * 1000),
      load: "shopping",
    };
  }

  test("riders book, read and cancel under their own name", async () => {
    const ada = house.authenticatedContext("ada").firestore();
    await assertSucceeds(setDoc(doc(ada, "bookings/second"), booking("ada")));
    await assertSucceeds(getDoc(doc(ada, "bookings/first")));
    await assertSucceeds(deleteDoc(doc(ada, "bookings/first")));
    await assertSucceeds(getDoc(doc(ada, "riders/ada")));
  });

  test("another rider is refused", async () => {
    const ben = house.authenticatedContext("ben").firestore();
    await assertFails(getDoc(doc(ben, "bookings/first")));
    await assertFails(deleteDoc(doc(ben, "bookings/first")));
    await assertFails(setDoc(doc(ben, "bookings/second"), booking("ada")));
    await assertFails(getDoc(doc(ben, "riders/ada")));
  });

  test("a visitor sees the bikes and nothing else", async () => {
    const visitor = house.unauthenticatedContext().firestore();
    await assertSucceeds(getDoc(doc(visitor, "bikes/heron")));
    await assertFails(getDoc(doc(visitor, "bookings/first")));
    await assertFails(getDoc(doc(visitor, "riders/ada")));
    await assertFails(setDoc(doc(visitor, "bookings/second"), booking("ada")));
  });
});
