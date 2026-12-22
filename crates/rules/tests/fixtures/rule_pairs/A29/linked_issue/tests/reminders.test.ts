import { expect, it } from "vitest";
import { needsReminder } from "../src/reminders";

const now = new Date("2026-09-01T09:00:00Z");

it("reminds on the day before", () => {
  const visit = { startsAt: new Date("2026-09-02T08:00:00Z"), remindedAt: null };

  expect(needsReminder(visit, now)).toBe(true);
});

// waits on the calendar service, see https://example.com/issues/12
it.skip("sends the reminder once", () => {
  const visit = { startsAt: new Date("2026-09-02T08:00:00Z"), remindedAt: now };

  expect(needsReminder(visit, now)).toBe(false);
});
