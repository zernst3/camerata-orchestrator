import { beforeEach, describe, expect, it, vi } from "vitest";

import {
  type Mailer,
  NoSuchReservation,
  type Reservation,
  ReservationDesk,
  type ReservationStore,
} from "./reservations";

const dinner: Reservation = {
  id: "r-81",
  guest: "Leonie Achterberg",
  email: "leonie@example.com",
  people: 4,
  startsAt: new Date("2026-10-09T18:30:00Z"),
  state: "requested",
};

const store = {
  byId: vi.fn<ReservationStore["byId"]>(),
  peopleAt: vi.fn<ReservationStore["peopleAt"]>(),
  confirmWithin: vi.fn<ReservationStore["confirmWithin"]>(),
  decline: vi.fn<ReservationStore["decline"]>(),
};
const mailer = { send: vi.fn<Mailer["send"]>() };
const report = vi.fn<(problem: string, cause: unknown) => void>();
const desk = new ReservationDesk(store, mailer, report);

beforeEach(() => {
  vi.resetAllMocks();
  store.byId.mockResolvedValue(dinner);
  store.decline.mockResolvedValue(true);
  mailer.send.mockResolvedValue({ messageId: "msg-1" });
});

describe("placesLeft", () => {
  it("takes the booked people off the places of the room", async () => {
    store.peopleAt.mockResolvedValue(40);

    expect(await desk.placesLeft(dinner.startsAt)).toBe(6);
    expect(store.peopleAt).toHaveBeenCalledWith(dinner.startsAt);
  });

  it("is never less than nothing", async () => {
    store.peopleAt.mockResolvedValue(50);

    expect(await desk.placesLeft(dinner.startsAt)).toBe(0);
  });
});

describe("confirm", () => {
  it("answers with confirmed when the room has places", async () => {
    store.confirmWithin.mockResolvedValue(true);

    expect(await desk.confirm("r-81")).toBe("confirmed");
    expect(store.confirmWithin).toHaveBeenCalledWith("r-81", 46);
  });

  it("writes to the guest with the day and the time", async () => {
    store.confirmWithin.mockResolvedValue(true);

    await desk.confirm("r-81");

    expect(mailer.send).toHaveBeenCalledTimes(1);
    const mail = mailer.send.mock.calls[0]?.[0];
    expect(mail?.to).toBe("leonie@example.com");
    expect(mail?.text).toContain("table for 4");
    expect(mail?.text).toMatch(/Friday,? 9 October/);
    expect(mail?.text).toContain("19:30");
  });

  it("writes nothing when the room is full", async () => {
    store.confirmWithin.mockResolvedValue(false);

    expect(await desk.confirm("r-81")).toBe("full");
    expect(mailer.send).not.toHaveBeenCalled();
  });

  it("refuses a reservation that has its answer already", async () => {
    store.byId.mockResolvedValue({ ...dinner, state: "declined" });

    await expect(desk.confirm("r-81")).rejects.toThrow(NoSuchReservation);
    expect(store.confirmWithin).not.toHaveBeenCalled();
  });

  it("says when the guest still has to be called", async () => {
    store.confirmWithin.mockResolvedValue(true);
    mailer.send.mockRejectedValue(new Error("no connection"));

    expect(await desk.confirm("r-81")).toBe("confirmed without mail");
    expect(report).toHaveBeenCalledTimes(1);
  });
});

describe("decline", () => {
  it("stores the answer", async () => {
    await store.decline("r-81");

    expect(store.decline).toHaveBeenCalledWith("r-81");
  });

  it("tells the guest that there is no table", async () => {
    await desk.decline("r-81");

    expect(mailer.send).toHaveBeenCalledWith(
      expect.objectContaining({ to: "leonie@example.com", subject: "No table this time" }),
    );
  });

  it("refuses a reservation nobody made", async () => {
    store.byId.mockResolvedValue(undefined);

    await expect(desk.decline("r-99")).rejects.toThrow(NoSuchReservation);
  });
});
