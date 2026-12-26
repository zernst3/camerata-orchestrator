import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { HireRefused, startHire, type Hire } from "./hires.js";

function jettyAtWork() {
  return {
    store: {
      add: vi.fn(async (hire: Omit<Hire, "id">): Promise<Hire> => ({ id: "h-311", ...hire })),
      find: vi.fn(),
      cancel: vi.fn(async () => {}),
      close: vi.fn(),
    },
    terminal: { charge: vi.fn(async () => {}) },
  };
}

beforeEach(() => {
  vi.useFakeTimers();
  vi.setSystemTime(new Date("2026-07-18T13:00:00Z"));
});

afterEach(() => {
  vi.useRealTimers();
});

describe("startHire", () => {
  it("charges the first hour and the later ones", async () => {
    const jetty = jettyAtWork();

    await startHire(jetty, { boat: "rowing-boat", skipper: "Marit Aune", hours: 3 });

    expect(jetty.terminal.charge).toHaveBeenCalledWith(4200, "h-311-hire");
  });

  it("charges a day sailer by its own rate", async () => {
    const jetty = jettyAtWork();

    await startHire(jetty, { boat: "day-sailer", skipper: "Marit Aune", hours: 2 });

    expect(jetty.terminal.charge).toHaveBeenCalledWith(8000, "h-311-hire");
  });

  it("wants the boat back when the hours are over", async () => {
    const hire = await startHire(jettyAtWork(), {
      boat: "canoe",
      skipper: "Owen Pryce",
      hours: 4,
    });

    expect(hire.dueAt).toEqual(new Date("2026-07-18T17:00:00Z"));
  });

  it("takes the hire back when the card is declined", async () => {
    const jetty = jettyAtWork();
    jetty.terminal.charge.mockRejectedValueOnce(new Error("card declined"));

    await expect(
      startHire(jetty, { boat: "canoe", skipper: "Owen Pryce", hours: 1 }),
    ).rejects.toThrow("card declined");
    expect(jetty.store.cancel).toHaveBeenCalledWith("h-311");
  });

  it.each([0, 1.5, 9])("refuses a hire of %s hours", async (hours) => {
    const jetty = jettyAtWork();

    await expect(
      startHire(jetty, { boat: "canoe", skipper: "Owen Pryce", hours }),
    ).rejects.toThrow(HireRefused);
    expect(jetty.store.add).not.toHaveBeenCalled();
  });
});
