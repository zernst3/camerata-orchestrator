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
    private readonly report: (problem: string, cause: unknown) => void,
  ) {}

  /** How many people the room still has places for at a time. */
  async placesLeft(startsAt: Date): Promise<number> {
    return Math.max(0, PLACES - (await this.store.peopleAt(startsAt)));
  }

  /**
   * Confirms a reservation and writes to the guest, or says that the room is full. The answer stays
   * stored when the mail doesn't go out, and the desk then has to call the guest.
   */
  async confirm(id: string): Promise<"confirmed" | "confirmed without mail" | "full"> {
    const reservation = await this.requested(id);
    if (!(await this.store.confirmWithin(id, PLACES))) {
      return "full";
    }
    const mailed = await this.mailed({
      to: reservation.email,
      subject: "Your table at Wrenfield",
      text:
        `Dear ${reservation.guest}, your table for ${reservation.people} is booked for ` +
        `${whenFormat.format(reservation.startsAt)}.`,
    });
    return mailed ? "confirmed" : "confirmed without mail";
  }

  /** Turns a reservation down and tells the guest. A lost mail is handled as in `confirm`. */
  async decline(id: string): Promise<"declined" | "declined without mail"> {
    const reservation = await this.requested(id);
    if (!(await this.store.decline(id))) {
      throw new NoSuchReservation(`Nobody waits for an answer to ${id}.`);
    }
    const mailed = await this.mailed({
      to: reservation.email,
      subject: "No table this time",
      text:
        `Dear ${reservation.guest}, we have no table left for ` +
        `${whenFormat.format(reservation.startsAt)}. We hope to see you another day.`,
    });
    return mailed ? "declined" : "declined without mail";
  }

  private async mailed(mail: Mail): Promise<boolean> {
    try {
      await this.mailer.send(mail);
      return true;
    } catch (error) {
      this.report("A mail to a guest did not go out.", error);
      return false;
    }
  }

  private async requested(id: string): Promise<Reservation> {
    const reservation = await this.store.byId(id);
    if (reservation?.state !== "requested") {
      throw new NoSuchReservation(`Nobody waits for an answer to ${id}.`);
    }
    return reservation;
  }
}
