import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { test } from "node:test";

import { build } from "../src/app.ts";
import { priceFor, refundFor } from "../src/prices.ts";
import { openStore } from "../src/store.ts";

const NOW = new Date("2027-02-01T10:00:00Z");

/** A shop with one costume, two customers and a session that has ended. */
async function shop() {
  const store = openStore(":memory:");
  store.db.exec("INSERT INTO costumes (id, name, day_rate) VALUES (7, 'Harlequin', 2400)");
  const session = store.db.prepare("INSERT INTO sessions VALUES (?, ?, ?)");
  const hash = (token: string) => createHash("sha256").update(token).digest("hex");
  session.run(hash("ada"), 1, NOW.getTime() + 60_000);
  session.run(hash("ben"), 2, NOW.getTime() + 60_000);
  session.run(hash("old"), 1, NOW.getTime());

  const app = await build(store, () => NOW);
  const send = (token: string, method: "GET" | "POST", url: string, payload?: object) =>
    app.inject({ method, url, payload, headers: { authorization: `Bearer ${token}` } });
  const hire = (token: string, firstDay: string, lastDay: string, costumeId = 7) =>
    send(token, "POST", "/hires", { costumeId, firstDay, lastDay });
  return { send, hire };
}

test("the first day costs the full rate and further days half", () => {
  assert.equal(priceFor(2400, "2027-02-14", "2027-02-14"), 2400);
  assert.equal(priceFor(2400, "2027-02-27", "2027-03-01"), 4800);
});

test("a week has a tenth off and six days don't", () => {
  assert.equal(priceFor(2400, "2027-03-25", "2027-03-30"), 8400);
  assert.equal(priceFor(2400, "2027-03-25", "2027-03-31"), 8640);
});

test("a customer hires a costume and reads the hire again", async () => {
  const { send, hire } = await shop();
  const made = await hire("ada", "2027-02-20", "2027-02-21");
  assert.equal(made.statusCode, 201);
  assert.equal(made.json().price, 3600);
  const read = await send("ada", "GET", `/hires/${made.json().id}`);
  assert.deepEqual(read.json(), made.json());
});

test("a costume goes out once for a day", async () => {
  const { hire } = await shop();
  assert.equal((await hire("ada", "2027-02-20", "2027-02-22")).statusCode, 201);
  assert.equal((await hire("ben", "2027-02-22", "2027-02-23")).statusCode, 409);
  assert.equal((await hire("ben", "2027-02-18", "2027-02-20")).statusCode, 409);
  assert.equal((await hire("ben", "2027-02-23", "2027-02-23")).statusCode, 201);
});

test("days that are over, turned round or too many are refused", async () => {
  const { hire } = await shop();
  assert.equal((await hire("ada", "2027-01-31", "2027-02-02")).statusCode, 400);
  assert.equal((await hire("ada", "2027-02-01", "2027-02-01")).statusCode, 201);
  assert.equal((await hire("ada", "2027-03-02", "2027-03-01")).statusCode, 400);
  assert.equal((await hire("ada", "2027-03-01", "2027-04-30")).statusCode, 400);
  assert.equal((await hire("ada", "2027-03-01", "2027-04-29")).statusCode, 201);
  assert.equal((await hire("ada", "2027-05-01", "2027-05-01", 8)).statusCode, 404);
});

test("a hire is shown to the customer who made it and to nobody else", async () => {
  const { send, hire } = await shop();
  const { id } = (await hire("ada", "2027-02-20", "2027-02-20")).json();
  assert.equal((await send("ben", "GET", `/hires/${id}`)).statusCode, 404);
  assert.equal((await send("old", "GET", `/hires/${id}`)).statusCode, 401);
  assert.equal((await send("nobody", "GET", `/hires/${id}`)).statusCode, 401);
  assert.equal((await hire("old", "2027-03-01", "2027-03-01")).statusCode, 401);
});

test("the refund falls to half after two weeks and to nothing after three days", () => {
  assert.equal(refundFor(3601, "2027-02-20", "2027-02-06"), 3601);
  assert.equal(refundFor(3601, "2027-02-20", "2027-02-07"), 1800);
  assert.equal(refundFor(3601, "2027-02-20", "2027-02-17"), 1800);
  assert.equal(refundFor(3601, "2027-02-20", "2027-02-18"), 0);
});

test("a cancelled hire is refunded once and the costume is free again", async () => {
  const { send, hire } = await shop();
  const { id } = (await hire("ada", "2027-02-10", "2027-02-10")).json();
  assert.equal((await send("ben", "POST", `/hires/${id}/cancel`)).statusCode, 404);
  assert.equal((await send("old", "POST", `/hires/${id}/cancel`)).statusCode, 401);
  const cancelled = await send("ada", "POST", `/hires/${id}/cancel`);
  assert.equal(cancelled.json().refund, 1200);
  assert.equal((await send("ada", "POST", `/hires/${id}/cancel`)).statusCode, 409);
  assert.equal((await hire("ben", "2027-02-10", "2027-02-10")).statusCode, 201);
});

test("a hire that has begun can't be cancelled here", async () => {
  const { send, hire } = await shop();
  const { id } = (await hire("ada", "2027-02-01", "2027-02-03")).json();
  assert.equal((await send("ada", "POST", `/hires/${id}/cancel`)).statusCode, 409);
});
