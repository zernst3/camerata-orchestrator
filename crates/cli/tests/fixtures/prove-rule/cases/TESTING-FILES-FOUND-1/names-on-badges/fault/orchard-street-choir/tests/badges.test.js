"use strict";

const { badgeName, seatingPlan } = require("../src/members");

const choir = [
  { id: "m-1", name: "Odile Marchetti", voice: "alto", heightCm: 171 },
  { id: "m-2", name: "Hugo Lindqvist", voice: "bass", heightCm: 183 },
  { id: "m-3", name: "Odile Brandt", voice: "soprano", heightCm: 164 },
  { id: "m-4", name: "Wen", voice: "soprano", heightCm: 158 },
  { id: "m-5", name: "Samuel Adeyemi", voice: "tenor", heightCm: 176 },
];

describe("badgeName", () => {
  test("is the first name", () => {
    expect(badgeName(choir[1], choir)).toBe("Hugo");
  });

  test("has a letter more when two members share the first name", () => {
    expect(badgeName(choir[0], choir)).toBe("Odile M.");
    expect(badgeName(choir[2], choir)).toBe("Odile B.");
  });

  test("keeps a name of one word", () => {
    expect(badgeName(choir[3], choir)).toBe("Wen");
  });
});

describe("seatingPlan", () => {
  test("goes by voice and then by height", () => {
    expect(seatingPlan(choir, 3)).toEqual([
      ["Wen", "Odile B.", "Odile M."],
      ["Samuel", "Hugo"],
    ]);
  });

  test("is empty without members", () => {
    expect(seatingPlan([], 8)).toEqual([]);
  });
});
