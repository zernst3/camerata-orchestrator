import { paylane } from "./paylane.js";

export interface Owed {
  reference: string;
  amountCents: number;
  currency: string;
}

/** The payment of a finished payment page, or null while it is not paid or was for something else. */
export async function settledPayment(sessionId: string, owed: Owed): Promise<string | null> {
  const session = await paylane.readSession(sessionId);
  if (session.status !== "paid" || session.reference !== owed.reference) return null;
  if (session.amount !== owed.amountCents || session.currency !== owed.currency) return null;
  return session.payment_id;
}
