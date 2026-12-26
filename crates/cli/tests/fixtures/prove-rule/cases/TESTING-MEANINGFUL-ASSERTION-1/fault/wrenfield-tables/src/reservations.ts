/** Table reservations of the restaurant. The database and the mail service are handed in. */

export interface Reservation {
  id: string;
  guest: string;
  email: string;
  people: number;
  startsAt: Date;
  state: "requested" | "confirmed" | "declined";
}

export interface ReservationStore {
  byId(id: string): Promise<Reservation | undefined>;
  /** The people of all confirmed reservations that overlap with the one that begins at `startsAt`. */
  peopleAt(startsAt: Date): Promise<number>;
  /**
   * Confirms a requested reservation while the room has places for it, in one transaction, and
   * says whether it did.
   */
  confirmWithin(id: string, places: number): Promise<boolean>;
  /** Declines a reservation that still waits for its answer, and says whether it did. */
  decline(id: string): Promise<boolean>;
}

export interface Mail {
  to: string;
  subject: string;
  text: string;
}

export interface Mailer {
  send(mail: Mail): Promise<{ messageId: string }>;
}

export const PLACES = 46;

const whenFormat = new Intl.DateTimeFormat("en-GB", {
  weekday: "long",
  day: "numeric",
  month: "long",
  hour: "2-digit",
  minute: "2-digit",
  timeZone: "Europe/London",
});

export class NoSuchReservation extends Error {}

export class ReservationDesk {
  constructor(
    private readonly store: ReservationStore,
    private readonly mailer: Mailer,
  ) {}

  /** How many people the room still has places for at a time. */
  async placesLeft(startsAt: Date): Promise<number> {
    return Math.max(0, PLACES - (await this.store.peopleAt(startsAt)));
  }

  /** Confirms a reservation and writes to the guest, or says that the room is full. */
  async confirm(id: string): Promise<"confirmed" | "full"> {
    const reservation = await this.requested(id);
    if (!(await this.store.confirmWithin(id, PLACES))) {
      return "full";
    }
    await this.mailer.send({
      to: reservation.email,
      subject: "Your table at Wrenfield",
      text:
        `Dear ${reservation.guest}, your table for ${reservation.people} is booked for ` +
        `${whenFormat.format(reservation.startsAt)}.`,
    });
    return "confirmed";
  }

  /** Turns a reservation down and tells the guest. */
  async decline(id: string): Promise<void> {
    const reservation = await this.requested(id);
    if (!(await this.store.decline(id))) {
      throw new NoSuchReservation(`Nobody waits for an answer to ${id}.`);
    }
    await this.mailer.send({
      to: reservation.email,
      subject: "No table this time",
      text:
        `Dear ${reservation.guest}, we have no table left for ` +
        `${whenFormat.format(reservation.startsAt)}. We hope to see you another day.`,
    });
  }

  private async requested(id: string): Promise<Reservation> {
    const reservation = await this.store.byId(id);
    if (reservation?.state !== "requested") {
      throw new NoSuchReservation(`Nobody waits for an answer to ${id}.`);
    }
    return reservation;
  }
}
