import { setTimeout as pause } from "node:timers/promises";

import { z } from "zod";

import { inTransaction, pool } from "./db.js";

const { CARRIER_TOKEN } = z.object({ CARRIER_TOKEN: z.string().min(1) }).parse(process.env);

const PAUSE_MS = 20_000;
const MOST_TRIES = 6;

type Waiting = { id: string; grams: number; name: string; street: string; country: string };

const stopping = new AbortController();
process.on("SIGTERM", () => stopping.abort());

async function askCarrier({ id, ...parcel }: Waiting): Promise<string> {
  const answer = await fetch("https://api.parcel-carrier.example/v2/labels", {
    method: "POST",
    headers: {
      authorization: `Bearer ${CARRIER_TOKEN}`,
      "content-type": "application/json",
      "idempotency-key": id,
    },
    body: JSON.stringify(parcel),
    signal: AbortSignal.timeout(10_000),
  });
  if (!answer.ok) {
    throw new Error(`the carrier answered ${answer.status}`);
  }
  return z.object({ ref: z.string().min(1) }).parse(await answer.json()).ref;
}

/** Gets a label for the oldest order that waits for one. False when there is nothing to do. */
function labelNext(): Promise<boolean> {
  return inTransaction(async (db) => {
    const { rows } = await db.query<Waiting>(
      `SELECT o.id, o.grams, c.name, c.street, c.country
         FROM orders o JOIN cafes c ON c.id = o.cafe_id
        WHERE o.label_ref IS NULL AND o.label_tries < $1 AND o.label_after <= now()
        ORDER BY o.placed_at LIMIT 1 FOR UPDATE OF o SKIP LOCKED`,
      [MOST_TRIES],
    );
    const order = rows[0];
    if (!order) {
      return false;
    }
    try {
      const ref = await askCarrier(order);
      await db.query("UPDATE orders SET label_ref = $2 WHERE id = $1", [order.id, ref]);
    } catch (error) {
      console.error("no label", { order: order.id, error });
      await db.query(
        `UPDATE orders SET label_tries = label_tries + 1,
                label_after = now() + interval '5 minutes' * (label_tries + 1)
          WHERE id = $1`,
        [order.id],
      );
    }
    return true;
  });
}

while (!stopping.signal.aborted) {
  const found = await labelNext().catch((error: unknown) => {
    console.error("labels stopped for a moment", error);
    return false;
  });
  if (!found) {
    await pause(PAUSE_MS, undefined, { signal: stopping.signal }).catch(() => undefined);
  }
}
await pool.end();
