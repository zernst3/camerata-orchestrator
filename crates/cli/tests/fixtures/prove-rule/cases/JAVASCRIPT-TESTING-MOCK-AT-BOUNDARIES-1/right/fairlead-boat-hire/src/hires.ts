import { hireFee, lateFee, type Boat } from "./fees.js";

const HOUR = 60 * 60 * 1000;
const LONGEST_HIRE = 8;

export interface Hire {
  id: string;
  boat: Boat;
  skipper: string;
  dueAt: Date;
  returnedAt?: Date;
}

export interface HireStore {
  add(hire: Omit<Hire, "id">): Promise<Hire>;
  find(id: string): Promise<Hire | undefined>;
  /** Takes back a hire that was never paid for. */
  cancel(id: string): Promise<void>;
  /** Closes the hire, and answers false when it was closed before. */
  close(id: string, returnedAt: Date): Promise<boolean>;
}

/** The card terminal on the jetty. The reference keeps it from taking the same payment twice. */
export interface CardTerminal {
  charge(cents: number, reference: string): Promise<void>;
}

export interface Jetty {
  store: HireStore;
  terminal: CardTerminal;
}

export class HireRefused extends Error {}

export async function startHire(
  jetty: Jetty,
  request: { boat: Boat; skipper: string; hours: number },
): Promise<Hire> {
  const { boat, skipper, hours } = request;
  if (!Number.isInteger(hours) || hours < 1 || hours > LONGEST_HIRE) {
    throw new HireRefused(`A boat is hired for one to ${LONGEST_HIRE} whole hours`);
  }
  const hire = await jetty.store.add({
    boat,
    skipper,
    dueAt: new Date(Date.now() + hours * HOUR),
  });
  try {
    await jetty.terminal.charge(hireFee(boat, hours), `${hire.id}-hire`);
  } catch (error) {
    await jetty.store.cancel(hire.id);
    throw error;
  }
  return hire;
}

/** Takes the boat back and charges what came on top, in cents. */
export async function endHire(jetty: Jetty, id: string): Promise<number> {
  const hire = await jetty.store.find(id);
  if (!hire) {
    throw new HireRefused("There is no such hire");
  }
  const returnedAt = hire.returnedAt ?? new Date();
  const extra = lateFee(hire.boat, hire.dueAt, returnedAt);
  if (extra > 0) {
    await jetty.terminal.charge(extra, `${hire.id}-late`);
  }
  await jetty.store.close(hire.id, returnedAt);
  return extra;
}
