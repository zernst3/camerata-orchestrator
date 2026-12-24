import type { PoolClient } from "pg";
import { pool } from "../db.js";

export interface Mail {
  to: string;
  subject: string;
  body: string;
}

/** Puts a mail in the outbox. The worker sends it and tries again when that fails. */
export async function queueMail(mail: Mail, db: Pick<PoolClient, "query"> = pool): Promise<void> {
  await db.query("insert into outbox (kind, receiver, subject, body) values ('mail', $1, $2, $3)", [
    mail.to,
    mail.subject,
    mail.body,
  ]);
}

/** Puts a text message in the outbox. */
export async function queueText(phone: string, body: string, db: Pick<PoolClient, "query"> = pool): Promise<void> {
  await db.query("insert into outbox (kind, receiver, body) values ('text', $1, $2)", [phone, body]);
}
