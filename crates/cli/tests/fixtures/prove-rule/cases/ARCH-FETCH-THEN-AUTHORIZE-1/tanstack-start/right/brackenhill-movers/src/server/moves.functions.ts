import { notFound } from "@tanstack/react-router";
import { createServerFn } from "@tanstack/react-start";
import { z } from "zod";

import { customerSession, query } from "./account";

const moveId = z.object({ moveId: z.uuid() });

type MoveRow = { id: string; reference: string; moving_on: string; status: string };

/** The moves of the customer, for the overview. */
export const myMoves = createServerFn({ method: "GET" })
  .middleware([customerSession])
  .handler(async ({ context }) => {
    return query<MoveRow>(
      `SELECT id, reference, moving_on::text, status FROM moves
        WHERE customer_id = $1 ORDER BY moving_on DESC LIMIT 50`,
      [context.customer.id],
    );
  });

export type MovePlan = MoveRow & {
  contact_name: string;
  contact_phone: string;
  from_address: string;
  to_address: string;
  key_notes: string;
};

/** Everything the page of one move shows: the day, both addresses and who to call. */
export const movePlan = createServerFn({ method: "GET" })
  .middleware([customerSession])
  .validator(moveId)
  .handler(async ({ data, context }) => {
    const [plan] = await query<MovePlan>(
      `SELECT id, reference, moving_on::text, status, contact_name, contact_phone,
              from_address, to_address, key_notes
         FROM moves WHERE id = $1 AND customer_id = $2`,
      [data.moveId, context.customer.id],
    );
    if (!plan) throw notFound();
    const boxes = await query<{ room: string; count: number }>(
      "SELECT room, count(*)::int AS count FROM boxes WHERE move_id = $1 GROUP BY room ORDER BY room",
      [plan.id],
    );
    return { plan, boxes };
  });

const DAY = 24 * 60 * 60 * 1000;

/** A move can be called off by its customer until two days before the van comes. */
export const callOffMove = createServerFn({ method: "POST" })
  .middleware([customerSession])
  .validator(moveId)
  .handler(async ({ data, context }) => {
    const [move] = await query<{ customer_id: string; moving_on: Date; status: string }>(
      "SELECT customer_id, moving_on, status FROM moves WHERE id = $1",
      [data.moveId],
    );
    if (!move || move.customer_id !== context.customer.id) throw notFound();
    if (move.status !== "booked" || move.moving_on.getTime() - Date.now() < 2 * DAY) {
      return { calledOff: false };
    }
    const changed = await query<{ id: string }>(
      `UPDATE moves SET status = 'called_off' WHERE id = $1 AND status = 'booked' RETURNING id`,
      [data.moveId],
    );
    return { calledOff: changed.length === 1 };
  });

const boxLabel = z.object({
  moveId: z.uuid(),
  room: z.enum(["kitchen", "living room", "bedroom", "bathroom", "cellar", "garage"]),
  label: z.string().trim().min(1).max(60),
});

/** Adds a box to the packing list. */
export const addBox = createServerFn({ method: "POST" })
  .middleware([customerSession])
  .validator(boxLabel)
  .handler(async ({ data, context }) => {
    const added = await query<{ id: string }>(
      `INSERT INTO boxes (move_id, room, label)
       SELECT id, $3, $4 FROM moves WHERE id = $1 AND customer_id = $2 RETURNING id`,
      [data.moveId, context.customer.id, data.room, data.label],
    );
    if (!added[0]) throw notFound();
    return added[0];
  });
