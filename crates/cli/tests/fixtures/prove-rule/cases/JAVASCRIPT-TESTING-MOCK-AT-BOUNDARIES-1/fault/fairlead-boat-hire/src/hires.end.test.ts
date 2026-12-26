import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { lateFee } from "./fees.js";
import { endHire, HireRefused, type Hire } from "./hires.js";

vi.mock("./fees.js");

const hire: Hire = {
  id: "h-311",
  boat: "rowing-boat",
  skipper: "Marit Aune",
  dueAt: new Date("2026-07-18T17:00:00Z"),
};

beforeEach(() => {
  vi.useFakeTimers();
  vi.mocked(lateFee).mockReturnValue(0);
});

afterEach(() => {
  vi.useRealTimers();
});

describe("endHire", () => {
  it("charges nothing more for a boat that is back in time", async () => {
    vi.setSystemTime(new Date("2026-07-18T16:55:00Z"));
    const jetty = jettyWith(hire);

    expect(await endHire(jetty, "h-311")).toBe(0);
    expect(jetty.terminal.charge).not.toHaveBeenCalled();
  });

  it("charges for the time after the agreed hour", async () => {
    vi.setSystemTime(new Date("2026-07-18T17:50:00Z"));
    vi.mocked(lateFee).mockReturnValue(1500);
    const jetty = jettyWith(hire);

    expect(await endHire(jetty, "h-311")).toBe(1500);
    expect(jetty.terminal.charge).toHaveBeenCalledWith(1500, "h-311-late");
  });

  it("keeps the hire open when the terminal is out of reach", async () => {
    vi.setSystemTime(new Date("2026-07-18T18:20:00Z"));
    vi.mocked(lateFee).mockReturnValue(2250);
    const jetty = jettyWith(hire);
    jetty.terminal.charge.mockRejectedValueOnce(new Error("terminal offline"));

    await expect(endHire(jetty, "h-311")).rejects.toThrow("terminal offline");
    expect(jetty.store.close).not.toHaveBeenCalled();
  });

  it("closes the hire at the time the boat came in", async () => {
    vi.setSystemTime(new Date("2026-07-18T16:55:00Z"));
    const jetty = jettyWith(hire);

    await endHire(jetty, "h-311");

    expect(jetty.store.close).toHaveBeenCalledWith("h-311", new Date("2026-07-18T16:55:00Z"));
  });

  it("refuses a hire that nobody knows", async () => {
    await expect(endHire(jettyWith(undefined), "h-999")).rejects.toThrow(HireRefused);
  });
});

function jettyWith(found: Hire | undefined) {
  return {
    store: {
      add: vi.fn(),
      find: vi.fn(async () => found),
      cancel: vi.fn(),
      close: vi.fn(async () => true),
    },
    terminal: { charge: vi.fn(async () => {}) },
  };
}
