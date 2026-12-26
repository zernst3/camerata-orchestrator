import { createHash } from "node:crypto";
import { DatabaseSync } from "node:sqlite";

export interface Hire {
  id: number;
  costumeId: number;
  firstDay: string;
  lastDay: string;
  price: number;
  cancelledOn: string | null;
  refund: number | null;
}

const HIRE = `id, costume_id AS costumeId, first_day AS firstDay, last_day AS lastDay, price,
  cancelled_on AS cancelledOn, refund`;

export function openStore(file: string) {
  const db = new DatabaseSync(file, { timeout: 2000 });
  db.exec(`
    CREATE TABLE IF NOT EXISTS sessions (
      token_hash TEXT PRIMARY KEY,
      customer_id INTEGER NOT NULL,
      ends_at INTEGER NOT NULL
    ) STRICT;
    CREATE TABLE IF NOT EXISTS costumes (
      id INTEGER PRIMARY KEY,
      name TEXT NOT NULL,
      day_rate INTEGER NOT NULL CHECK (day_rate > 0)
    ) STRICT;
    CREATE TABLE IF NOT EXISTS hires (
      id INTEGER PRIMARY KEY,
      costume_id INTEGER NOT NULL REFERENCES costumes (id),
      customer_id INTEGER NOT NULL,
      first_day TEXT NOT NULL,
      last_day TEXT NOT NULL CHECK (last_day >= first_day),
      price INTEGER NOT NULL CHECK (price > 0),
      cancelled_on TEXT,
      refund INTEGER CHECK (refund BETWEEN 0 AND price)
    ) STRICT;
    CREATE INDEX IF NOT EXISTS hires_by_costume ON hires (costume_id, first_day);
  `);

  return {
    db,

    customerOf(token: string, now: Date): number | undefined {
      const hash = createHash("sha256").update(token).digest("hex");
      const row = db
        .prepare("SELECT customer_id AS id FROM sessions WHERE token_hash = ? AND ends_at > ?")
        .get(hash, now.getTime());
      return row?.id as number | undefined;
    },

    dayRateOf(costumeId: number): number | undefined {
      const row = db.prepare("SELECT day_rate AS rate FROM costumes WHERE id = ?").get(costumeId);
      return row?.rate as number | undefined;
    },

    hireOf(customerId: number, id: number): Hire | undefined {
      return db
        .prepare(`SELECT ${HIRE} FROM hires WHERE id = ? AND customer_id = ?`)
        .get(id, customerId) as Hire | undefined;
    },

    /** Gives nothing back when somebody else has the costume on one of the days. */
    addHire(customerId: number, hire: Pick<Hire, "costumeId" | "firstDay" | "lastDay" | "price">) {
      const { costumeId, firstDay, lastDay, price } = hire;
      return db
        .prepare(
          `INSERT INTO hires (costume_id, customer_id, first_day, last_day, price)
           SELECT ?, ?, ?, ?, ?
           WHERE NOT EXISTS (
             SELECT 1 FROM hires
             WHERE costume_id = ? AND cancelled_on IS NULL AND first_day <= ? AND last_day >= ?
           )
           RETURNING ${HIRE}`,
        )
        .get(costumeId, customerId, firstDay, lastDay, price, costumeId, lastDay, firstDay) as
        | Hire
        | undefined;
    },

    /** Gives nothing back when the hire was cancelled before. */
    cancelHire(customerId: number, id: number, today: string, refund: number): Hire | undefined {
      return db
        .prepare(
          `UPDATE hires SET cancelled_on = ?, refund = ?
           WHERE id = ? AND customer_id = ? AND cancelled_on IS NULL
           RETURNING ${HIRE}`,
        )
        .get(today, refund, id, customerId) as Hire | undefined;
    },
  };
}

export type Store = ReturnType<typeof openStore>;
