import { paylane } from "./paylane.js";

/** The payment of a finished payment page, or null while it is not paid. */
export async function settledPayment(sessionId: string): Promise<string | null> {
  const session = await paylane.readSession(sessionId);
  return session.status === "paid" ? session.payment_id : null;
}
