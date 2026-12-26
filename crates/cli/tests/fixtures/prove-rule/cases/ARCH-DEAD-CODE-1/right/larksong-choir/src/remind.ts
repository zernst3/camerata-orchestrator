import { Resend } from "resend";
import { z } from "zod";

import { pool } from "./db.js";

const { RESEND_API_KEY } = z.object({ RESEND_API_KEY: z.string().min(1) }).parse(process.env);

const resend = new Resend(RESEND_API_KEY);

type Silent = {
  rehearsal_id: string;
  member_id: string;
  email: string;
  first_name: string;
  hall: string;
  starts: string;
};

const { rows } = await pool.query<Silent>(
  `SELECT r.id AS rehearsal_id, m.id AS member_id, m.email, m.first_name, r.hall,
          to_char(r.starts_at AT TIME ZONE 'Europe/Dublin', 'HH24:MI') AS starts
     FROM rehearsals r
     JOIN members m ON m.left_at IS NULL
     LEFT JOIN answers a ON a.rehearsal_id = r.id AND a.member_id = m.id
    WHERE (r.starts_at AT TIME ZONE 'Europe/Dublin')::date
            = (now() AT TIME ZONE 'Europe/Dublin')::date + 1
      AND a.member_id IS NULL
    ORDER BY m.id`,
);

let missed = 0;
for (const person of rows) {
  const { error } = await resend.emails.send(
    {
      from: "Larksong choir <rehearsals@larksong-choir.example>",
      to: person.email,
      subject: "Are you singing tomorrow?",
      text: `Hello ${person.first_name},\n\nwe rehearse tomorrow at ${person.starts} in ${person.hall}. Please tell us in the app whether you are coming.\n`,
    },
    { idempotencyKey: `remind/${person.rehearsal_id}/${person.member_id}` },
  );
  if (error) {
    missed += 1;
    console.error("reminder not sent", { member: person.member_id, reason: error.name });
  }
}

console.info("reminders", { asked: rows.length, missed });
await pool.end();
process.exitCode = missed > 0 ? 1 : 0;
