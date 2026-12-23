import { createHmac, randomUUID, timingSafeEqual } from "node:crypto";
import { z } from "zod";
import { config } from "../config.js";

const TIMEOUT_MS = 10_000;

const Session = z.object({
  id: z.string(),
  url: z.string().url(),
  status: z.enum(["open", "paid", "expired"]),
  reference: z.string().nullable(),
  amount: z.number().int(),
  currency: z.string(),
  payment_id: z.string().nullable(),
});

const Charge = z.object({ id: z.string(), status: z.enum(["paid", "declined"]) });
const Balance = z.object({ amount: z.number().int(), currency: z.string() });

export type PaylaneSession = z.infer<typeof Session>;

async function call(method: "GET" | "POST", path: string, body?: unknown, key?: string): Promise<unknown> {
  const res = await fetch(new URL(path, config.PAYLANE_URL), {
    method,
    headers: {
      Authorization: `Bearer ${config.PAYLANE_KEY}`,
      "Content-Type": "application/json",
      ...(key ? { "Idempotency-Key": key } : {}),
    },
    body: body === undefined ? undefined : JSON.stringify(body),
    signal: AbortSignal.timeout(TIMEOUT_MS),
  });
  if (!res.ok) throw new Error(`Paylane answered ${res.status} to ${method} ${path}`);
  return res.json();
}

/** Everything the server asks the payment service for. Each call fails after ten seconds. */
export const paylane = {
  /** Opens a payment page for one booking or pass. `reference` comes back with the session. */
  async openSession(order: {
    reference: string;
    amountCents: number;
    currency: string;
    returnTo: string;
  }): Promise<PaylaneSession> {
    return Session.parse(
      await call(
        "POST",
        "/v1/sessions",
        {
          reference: order.reference,
          amount: order.amountCents,
          currency: order.currency,
          return_url: `${config.SITE_URL}${order.returnTo}`,
        },
        `session-${randomUUID()}`,
      ),
    );
  },

  async readSession(id: string): Promise<PaylaneSession> {
    return Session.parse(await call("GET", `/v1/sessions/${encodeURIComponent(id)}`));
  },

  /** Charges the card that a member has saved. The same key never charges twice. */
  async chargeSavedCard(order: {
    customer: string;
    reference: string;
    /** A seat that was given back can be booked again under the same number. */
    bookedAt: Date;
    amountCents: number;
    currency: string;
  }): Promise<{ id: string; status: "paid" | "declined" }> {
    return Charge.parse(
      await call(
        "POST",
        "/v1/charges",
        {
          customer: order.customer,
          reference: order.reference,
          amount: order.amountCents,
          currency: order.currency,
        },
        `charge-${order.reference}-${order.bookedAt.getTime()}`,
      ),
    );
  },

  /** What the club still has to come from Paylane, for the page of the office. */
  async balance(): Promise<{ amount: number; currency: string }> {
    return Balance.parse(await call("GET", "/v1/balance"));
  },

  async refund(paymentId: string, amountCents: number): Promise<void> {
    await call("POST", "/v1/refunds", { payment: paymentId, amount: amountCents }, `refund-${paymentId}`);
  },
};

/** Whether an event was signed with the secret that Paylane and the club share. */
export function isSignedByPaylane(raw: Buffer, signature: string | undefined): boolean {
  if (!signature) return false;
  const expected = createHmac("sha256", config.PAYLANE_EVENTS_SECRET).update(raw).digest();
  const given = Buffer.from(signature, "hex");
  return given.length === expected.length && timingSafeEqual(given, expected);
}
