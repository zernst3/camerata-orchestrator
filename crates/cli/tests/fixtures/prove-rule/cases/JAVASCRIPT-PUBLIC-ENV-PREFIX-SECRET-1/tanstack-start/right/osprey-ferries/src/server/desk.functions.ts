import { createHash } from "node:crypto";

import { createMiddleware, createServerFn } from "@tanstack/react-start";
import { getCookie, setResponseHeader } from "@tanstack/react-start/server";
import pg from "pg";
import { z } from "zod";

import { readPayouts } from "../lib/stripe";

let pool: pg.Pool | undefined;

async function query<T extends pg.QueryResultRow>(text: string, values: unknown[]) {
  pool ??= new pg.Pool({ connectionString: process.env.DATABASE_URL, max: 6 }).on("error", (error) =>
    console.error("database connection lost", error.name),
  );
  try {
    return (await pool.query<T>(text, values)).rows;
  } catch (error) {
    console.error("query failed", (error as { code?: string }).code ?? "no code");
    throw new Error("The desk is not available right now. Please try again.");
  }
}

async function clerkOfRequest() {
  const token = getCookie("__Host-desk") ?? "";
  const found = await query<{ id: string; name: string }>(
    `SELECT c.id, c.name FROM desk_sessions s JOIN clerks c ON c.id = s.clerk_id
      WHERE s.token_hash = $1 AND s.expires_at > now()`,
    [createHash("sha256").update(token).digest("hex")],
  );
  return found[0] ?? null;
}

const clerkOnly = createMiddleware({ type: "function" }).server(async ({ next }) => {
  const clerk = await clerkOfRequest();
  if (!clerk) throw new Error("Please sign in at the desk first.");
  setResponseHeader("cache-control", "private, no-store");
  return next({ context: { clerk } });
});

/** The name for the header of the desk pages. */
export const clerkName = createServerFn({ method: "GET" }).handler(async () => {
  return (await clerkOfRequest())?.name ?? null;
});

/** The payouts page, for the clerks alone. */
export const payoutList = createServerFn({ method: "GET" })
  .middleware([clerkOnly])
  .validator(z.object({ after: z.string().regex(/^po_\w+$/).optional() }))
  .handler(({ data }) => readPayouts(process.env.STRIPE_SECRET_KEY ?? "", data.after));

/** Pays a ticket back when a sailing was called off. */
export const refundTicket = createServerFn({ method: "POST" })
  .middleware([clerkOnly])
  .validator(z.object({ ticketId: z.uuid() }))
  .handler(async ({ data, context }) => {
    const [ticket] = await query<{ payment_intent: string }>(
      `UPDATE tickets t SET refund_asked_by = $2 FROM sailings s
        WHERE t.id = $1 AND s.id = t.sailing_id AND s.called_off AND t.refunded_at IS NULL
        RETURNING t.payment_intent`,
      [data.ticketId, context.clerk.id],
    );
    if (!ticket) throw new Error("This ticket can't be paid back.");
    const answer = await fetch("https://api.stripe.com/v1/refunds", {
      method: "POST",
      headers: {
        authorization: `Bearer ${process.env.STRIPE_SECRET_KEY}`,
        "idempotency-key": `ticket-${data.ticketId}`,
      },
      body: new URLSearchParams({ payment_intent: ticket.payment_intent }),
      signal: AbortSignal.timeout(10_000),
    }).catch(() => null);
    if (!answer?.ok) {
      console.error("refund not made", answer?.status ?? "no answer");
      throw new Error("The money could not be paid back. Please try again.");
    }
    await query("UPDATE tickets SET refunded_at = now() WHERE id = $1", [data.ticketId]);
    return { refunded: true };
  });
