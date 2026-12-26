import assert from "node:assert/strict";
import { test } from "node:test";

import { type Appointment, mayMove, type Person, reminderAt } from "../src/appointments.ts";
import { clock, freeTimes } from "../src/times.ts";

const appointment: Appointment = {
  id: "a1",
  patientId: "p1",
  midwife: "Oona",
  startsAt: new Date("2027-04-14T09:30:00Z"),
  state: "booked",
};
const patient: Person = { id: "p1", role: "patient", name: "Ruth" };

test("free times leave out visits and what is booked", () => {
  const shift = { midwife: "Oona", from: 540, to: 660, away: [{ from: 600, to: 615 }] };
  const free = freeTimes(shift, [{ from: 540, to: 555 }], 30);
  assert.deepEqual(free.map(clock), ["09:15", "09:30", "10:15", "10:30"]);
});

test("a patient moves only their own appointment and only until a day before", () => {
  assert.equal(mayMove(patient, appointment, new Date("2027-04-13T09:30:00Z")), true);
  assert.equal(mayMove(patient, appointment, new Date("2027-04-13T09:31:00Z")), false);
  assert.equal(mayMove({ ...patient, id: "p2" }, appointment, new Date("2027-04-01T08:00:00Z")), false);
});

test("a midwife moves the appointments with them and the front desk any, until they begin", () => {
  const before = new Date("2027-04-14T09:29:00Z");
  const oona: Person = { id: "m1", role: "midwife", name: "Oona" };
  const desk: Person = { id: "d1", role: "front desk", name: "Pim" };
  assert.equal(mayMove(oona, appointment, before), true);
  assert.equal(mayMove({ ...oona, name: "Greta" }, appointment, before), false);
  assert.equal(mayMove(desk, appointment, before), true);
  assert.equal(mayMove(desk, appointment, appointment.startsAt), false);
  assert.equal(mayMove(desk, { ...appointment, state: "cancelled" }, before), false);
});

test("a reminder goes out two days ahead and in the daytime", () => {
  const booked = new Date("2027-04-01T08:00:00Z");
  const at = (startsAt: string) =>
    reminderAt({ ...appointment, startsAt: new Date(startsAt) }, booked)?.toISOString();
  assert.equal(at("2027-04-14T09:30:00Z"), "2027-04-12T09:30:00.000Z");
  assert.equal(at("2027-04-14T07:15:00Z"), "2027-04-12T08:00:00.000Z");
  assert.equal(at("2027-04-14T20:15:00Z"), "2027-04-12T19:00:00.000Z");
  assert.equal(reminderAt(appointment, new Date("2027-04-13T08:00:00Z")), null);
});
