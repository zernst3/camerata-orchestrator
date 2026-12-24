import { config } from "../config.js";
import { many, together } from "../db.js";

/** Opens an account for everybody who has filled in the form and sends the welcome mail. */
export async function welcome(): Promise<void> {
  const open = await many(
    `select id, email, name, phone, password_hash, wanted_role
       from applications where state = 'open' order by created_at limit 50`,
  );
  for (const person of open) {
    await together(async (tx) => {
      const taken = await tx.query(
        "update applications set state = 'accepted' where id = $1 and state = 'open' returning id",
        [person.id],
      );
      // Another copy of the worker was quicker.
      if (taken.rowCount !== 1) return;
      // Everybody begins as a member. The office reads the wish on the member's page and decides there.
      const wish = person.wanted_role === "coach" ? "Would like to teach." : "";
      await tx.query(
        `insert into members (email, name, phone, password_hash, office_note)
         values ($1, $2, $3, $4, $5) on conflict (email) do nothing`,
        [person.email, person.name, person.phone, person.password_hash, wish],
      );
      await tx.query("insert into outbox (kind, receiver, subject, body) values ('mail', $1, $2, $3)", [
        person.email,
        "Welcome to Acme Club",
        `Hello ${person.name}, your account is open. Sign in at ${config.SITE_URL}/login.`,
      ]);
    });
  }
}
