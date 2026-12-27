import { createServerFn } from "@tanstack/react-start";
import { z } from "zod";

import { currentPerson, rows } from "./people.server";
import { asTreasurer, signedIn, withTheirClock } from "./session";

/** Who is signed in, for the header with its choice of roles. */
export const whoAmI = createServerFn({ method: "GET" }).handler(async () => {
  const person = await currentPerson();
  return person ? { name: person.name, roles: person.roles } : null;
});

type WorkDay = { id: string; title: string; starts: string };

/** The days on which everybody mends fences and clears paths. */
export const workDays = createServerFn({ method: "GET" })
  .middleware([signedIn, withTheirClock])
  .handler(async ({ context }) => {
    return rows<WorkDay>(
      `SELECT id, title, to_char(starts_at AT TIME ZONE $1, 'YYYY-MM-DD HH24:MI') AS starts
         FROM work_days WHERE starts_at BETWEEN now() AND now() + interval '90 days'
        ORDER BY starts_at LIMIT 30`,
      [context.zone],
    );
  });

export type Due = {
  id: string;
  plot: string;
  gardener: string;
  email: string;
  cents: number;
  due_on: string;
};

/** Rents that nobody has paid yet, the oldest first. */
export const openDues = createServerFn({ method: "GET" })
  .middleware([asTreasurer])
  .handler(async () => {
    return rows<Due>(
      `SELECT d.id, d.plot, p.name AS gardener, p.email, d.cents, d.due_on::text
         FROM dues d JOIN people p ON p.id = d.person_id
        WHERE d.paid_on IS NULL ORDER BY d.due_on, d.plot LIMIT 200`,
    );
  });

/** The treasurer ticks a rent off after looking at the bank statement. */
export const markPaid = createServerFn({ method: "POST" })
  .middleware([asTreasurer])
  .validator(z.object({ dueId: z.uuid() }))
  .handler(async ({ data, context }) => {
    const paid = await rows<{ paid_on: string }>(
      `UPDATE dues SET paid_on = current_date, ticked_by = $2
        WHERE id = $1 AND paid_on IS NULL RETURNING paid_on::text`,
      [data.dueId, context.person.id],
    );
    if (!paid[0]) throw new Error("This rent has been ticked off already.");
    return { paidOn: paid[0].paid_on };
  });
