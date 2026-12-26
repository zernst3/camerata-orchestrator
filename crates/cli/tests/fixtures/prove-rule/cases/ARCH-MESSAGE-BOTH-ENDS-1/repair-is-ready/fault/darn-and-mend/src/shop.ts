import { EventEmitter } from "node:events";

import nodemailer from "nodemailer";
import pg from "pg";
import { pino } from "pino";
import { z } from "zod";

export const settings = z
  .object({
    DATABASE_URL: z.string().min(1),
    SMTP_URL: z.string().min(1),
    MAIL_FROM: z.email(),
    SHOP_TOKEN_HASH: z.string().regex(/^[0-9a-f]{64}$/),
    PORT: z.coerce.number().int().default(8080),
  })
  .parse(process.env);

export const log = pino({ name: "darn-and-mend", redact: ["err.detail", "err.where"] });

export const pool = new pg.Pool({
  connectionString: settings.DATABASE_URL,
  max: 10,
  statement_timeout: 5_000,
});
pool.on("error", (error) => log.error({ err: error }, "database connection lost"));

const MAIL_TIMEOUT_MS = 15_000;
const mail = nodemailer.createTransport(settings.SMTP_URL, { from: settings.MAIL_FROM });

/** What happens in the shop, for the parts of the program that react to it. */
export const shopEvents = new EventEmitter();

type RepairEvent = { repairId: string };
type Contact = { customer: string; email: string; garment: string; price_cents: number };

async function contactOf(repairId: string): Promise<Contact> {
  const found = await pool.query<Contact>(
    `SELECT c.name AS customer, c.email, r.garment, r.price_cents
       FROM repairs r JOIN customers c ON c.id = r.customer_id WHERE r.id = $1`,
    [repairId],
  );
  const contact = found.rows[0];
  if (!contact) {
    throw new Error(`repair ${repairId} has no customer`);
  }
  return contact;
}

const euros = (cents: number) => `€${(cents / 100).toFixed(2)}`;

async function mailTicket({ repairId }: RepairEvent): Promise<void> {
  const { customer, email, garment, price_cents } = await contactOf(repairId);
  await mail.sendMail({
    to: email,
    subject: `We have your ${garment}`,
    text: [
      `Dear ${customer},`,
      `we have taken in your ${garment} for ${euros(price_cents)}.`,
      "We write to you as soon as you can pick it up.",
      "Darn & Mend",
    ].join("\n\n"),
    signal: AbortSignal.timeout(MAIL_TIMEOUT_MS),
  });
}

async function mailReady({ repairId }: RepairEvent): Promise<void> {
  const { customer, email, garment, price_cents } = await contactOf(repairId);
  await mail.sendMail({
    to: email,
    subject: `Your ${garment} is ready`,
    text: [
      `Dear ${customer},`,
      `your ${garment} is mended. Pick it up from Tuesday to Saturday, 10 to 18.`,
      `Please bring ${euros(price_cents)}.`,
      "Darn & Mend",
    ].join("\n\n"),
    signal: AbortSignal.timeout(MAIL_TIMEOUT_MS),
  });
}

async function orderThread({ colour }: { colour: string }): Promise<void> {
  await pool.query(
    `INSERT INTO shopping_list (item, added_at) VALUES ($1, now())
     ON CONFLICT (item) DO NOTHING`,
    [`thread, ${colour}`],
  );
}

type Reaction<T> = (event: T) => Promise<void>;

const stockReactions: Record<string, Reaction<{ colour: string }>> = {
  "thread.low": orderThread,
};

/** Runs a reaction after the answer has gone out, and writes down when it doesn't work. */
function reactTo<T>(name: string, reaction: Reaction<T>): void {
  shopEvents.on(name, (event: T) => {
    reaction(event).catch((error: unknown) => {
      log.error({ err: error, event: name, details: event }, "reaction to an event failed");
    });
  });
}

export function startReactions(): void {
  reactTo("repair.received", mailTicket);
  reactTo("repair.finished", mailReady);
  for (const [name, reaction] of Object.entries(stockReactions)) {
    reactTo(name, reaction);
  }
}
