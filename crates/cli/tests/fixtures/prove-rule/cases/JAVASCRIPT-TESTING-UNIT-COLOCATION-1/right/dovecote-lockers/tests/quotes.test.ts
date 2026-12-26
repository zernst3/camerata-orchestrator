import { describe, expect, it } from "vitest";

import { buildApp } from "../src/app.js";

const app = buildApp();

const priceList = [
  {
    name: "a book for one night",
    parcel: { length: 24, width: 17, height: 4, days: 1 },
    answer: { size: "small", cents: 0 },
  },
  {
    name: "a book for a week",
    parcel: { length: 24, width: 17, height: 4, days: 7 },
    answer: { size: "small", cents: 900 },
  },
  {
    name: "a pair of boots for two days",
    parcel: { length: 34, width: 30, height: 13, days: 2 },
    answer: { size: "medium", cents: 240 },
  },
  {
    name: "a sleeping bag for three days",
    parcel: { length: 50, width: 28, height: 28, days: 3 },
    answer: { size: "large", cents: 780 },
  },
  {
    name: "a standing lamp shade for the longest stay",
    parcel: { length: 44, width: 44, height: 39, days: 14 },
    answer: { size: "large", cents: 5070 },
  },
];

describe("quotes", () => {
  it.each(priceList)("prices $name", async ({ parcel, answer }) => {
    const response = await app.inject({ method: "POST", url: "/quotes", payload: parcel });
    expect(response.json()).toEqual(answer);
  });
});

describe("requests nobody can price", () => {
  it("answers a parcel without a height with 400", async () => {
    const response = await app.inject({
      method: "POST",
      url: "/quotes",
      payload: { length: 24, width: 17, days: 1 },
    });
    expect(response.statusCode).toBe(400);
    expect(response.json()).toEqual({ problem: "not-a-parcel" });
  });

  it("answers a parcel that fits in no locker with 422", async () => {
    const response = await app.inject({
      method: "POST",
      url: "/quotes",
      payload: { length: 180, width: 20, height: 10, days: 1 },
    });
    expect(response.statusCode).toBe(422);
    expect(response.json()).toEqual({ problem: "no-locker" });
  });
});
