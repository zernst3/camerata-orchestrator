import { createServerFn } from "@tanstack/react-start";
import { z } from "zod";

import { currentPerson, rows } from "./people.server";
import { managerOnly, signedIn } from "./session";

/** Who is signed in, for the header and the pages that differ by role. */
export const whoAmI = createServerFn({ method: "GET" }).handler(async () => {
  const person = await currentPerson();
  return person ? { name: person.name, role: person.role } : null;
});

type Evening = { id: string; title: string; starts_at: string; places_left: number };

/** The open evenings on the front page and on the notice board of the library. */
export const openEvenings = createServerFn({ method: "GET" }).handler(async () => {
  return rows<Evening>(
    `SELECT id, title, starts_at::text, places - booked AS places_left FROM evenings
      WHERE published AND starts_at BETWEEN now() AND now() + interval '60 days'
      ORDER BY starts_at LIMIT 30`,
  );
});

const machines = ["laser", "lathe", "kiln", "mill"] as const;

/** A member notes that they have had the introduction to a machine. A manager confirms it later. */
export const askForInduction = createServerFn({ method: "POST" })
  .middleware([signedIn])
  .validator(z.object({ machine: z.enum(machines) }))
  .handler(async ({ data, context }) => {
    await rows(
      `INSERT INTO inductions (person_id, machine) VALUES ($1, $2)
       ON CONFLICT (person_id, machine) DO NOTHING`,
      [context.person.id, data.machine],
    );
    return { asked: data.machine };
  });

export type Listed = {
  id: string;
  name: string;
  email: string;
  phone: string | null;
  emergency_contact: string | null;
  joined_on: string;
};

const listSearch = z.object({
  name: z.string().trim().max(60).default(""),
  page: z.number().int().min(1).max(200).default(1),
});

/** The list of members with the people to call in an emergency, fifty to a page. */
export const listMembers = createServerFn({ method: "GET" })
  .middleware([managerOnly])
  .validator(listSearch)
  .handler(async ({ data }) => {
    return rows<Listed>(
      `SELECT id, name, email, phone, emergency_contact, joined_on::text FROM people
        WHERE left_on IS NULL AND strpos(lower(name), lower($1)) > 0
        ORDER BY name, id LIMIT 50 OFFSET $2`,
      [data.name, (data.page - 1) * 50],
    );
  });

/** Ends a membership at the end of the month. The page offers it on the row of each member. */
export const endMembership = createServerFn({ method: "POST" })
  .middleware([managerOnly])
  .validator(z.object({ personId: z.uuid() }))
  .handler(async ({ data }) => {
    const ended = await rows<{ left_on: string }>(
      `UPDATE people SET left_on = (date_trunc('month', now()) + interval '1 month - 1 day')::date
        WHERE id = $1 AND role = 'member' AND left_on IS NULL RETURNING left_on::text`,
      [data.personId],
    );
    if (!ended[0]) throw new Error("This membership has ended already.");
    return { leftOn: ended[0].left_on };
  });
