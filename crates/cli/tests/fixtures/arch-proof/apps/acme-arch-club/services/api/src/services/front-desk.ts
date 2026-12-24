import type { PoolClient } from "pg";
import { many, one, together } from "../db.js";
import { queueMail } from "../lib/mail.js";
import { Refusal, found } from "../lib/refusal.js";

export interface Person {
  id: string;
  name: string;
  email: string;
}

export interface KeyLoan {
  id: string;
  locker: number;
  member: string;
  lent_by: string;
  lent_at: Date;
}

export interface Sale {
  article: string;
  cents: number;
}

/** What the desk sells, with the price in cents. */
const ARTICLES: Record<string, number> = {
  "tennis balls": 650,
  towel: 1_200,
  "hall shoes, one day": 300,
  water: 150,
  "grip tape": 450,
};

const LOCKERS = 120;
const PAWN_CENTS = 1_000;

/**
 * Everything the people at the front desk do: keys for the lockers, small sales, things that were
 * left behind and the book in which each shift writes what happened.
 */
export class FrontDesk {
  private worker: Person | null = null;

  /** The person at the desk. The router calls this first, with whoever is signed in. */
  startWith(worker: Person): void {
    this.worker = worker;
  }

  private get name(): string {
    if (!this.worker) throw new Refusal(401, "Please sign in.");
    return this.worker.name;
  }

  // ── Lockers ──────────────────────────────────────────────────────────────

  /** The numbers of the lockers that nobody has. */
  async freeLockers(): Promise<number[]> {
    // There are never more loans than lockers.
    const taken = await many("select locker from key_loans where given_back_at is null limit $1", [LOCKERS]);
    const numbers = new Set(taken.map((loan) => loan.locker));
    return Array.from({ length: LOCKERS }, (_, n) => n + 1).filter((n) => !numbers.has(n));
  }

  async openLoans(): Promise<KeyLoan[]> {
    return many(
      `select k.id, k.locker, m.name as member, k.lent_by, k.lent_at
         from key_loans k join members m on m.id = k.member_id
        where k.given_back_at is null
        order by k.lent_at
        limit $1`,
      [LOCKERS],
    );
  }

  /** Hands out a key and takes the pawn from the member's credit. */
  async lendKey(memberId: string, locker: number): Promise<string> {
    if (locker < 1 || locker > LOCKERS) throw new Refusal(400, "There is no locker with this number.");
    return together(async (tx) => {
      await this.take(tx, memberId, PAWN_CENTS);
      const loan = await tx.query(
        `insert into key_loans (locker, member_id, lent_by) values ($1, $2, $3)
         on conflict (locker) where given_back_at is null do nothing
         returning id`,
        [locker, memberId, this.name],
      );
      const row = loan.rows[0];
      if (!row) throw new Refusal(409, "This locker is taken.");
      return row.id as string;
    });
  }

  /** Takes a key back and gives the pawn back. */
  async takeKeyBack(loanId: string): Promise<void> {
    await together(async (tx) => {
      const loan = await tx.query(
        "update key_loans set given_back_at = now() where id = $1 and given_back_at is null returning member_id",
        [loanId],
      );
      const row = loan.rows[0];
      if (!row) throw new Refusal(409, "This key is back already.");
      await tx.query("update members set credit_cents = credit_cents + $2 where id = $1", [
        row.member_id,
        PAWN_CENTS,
      ]);
    });
  }

  // ── Small sales ──────────────────────────────────────────────────────────

  articles(): Sale[] {
    return Object.entries(ARTICLES).map(([article, cents]) => ({ article, cents }));
  }

  /** Sells an article and takes its price from the member's credit. */
  async sell(memberId: string, article: string): Promise<Sale> {
    const cents = ARTICLES[article];
    if (cents === undefined) throw new Refusal(404, "We don't sell this.");
    await together(async (tx) => {
      await this.take(tx, memberId, cents);
      await tx.query("insert into desk_sales (member_id, article, amount_cents, sold_by) values ($1, $2, $3, $4)", [
        memberId,
        article,
        cents,
        this.name,
      ]);
    });
    return { article, cents };
  }

  /** What each person at the desk has sold today, for the count in the evening. */
  async salesOfToday(): Promise<{ sold_by: string; cents: number; sales: number }[]> {
    return many(
      `select sold_by, sum(amount_cents)::int as cents, count(*)::int as sales
         from desk_sales where created_at::date = current_date
        group by sold_by order by sold_by limit 50`,
    );
  }

  // ── Left behind ──────────────────────────────────────────────────────────

  async keepFound(what: string, where: string): Promise<string> {
    const thing = await one(
      "insert into found_things (what, found_where, found_by) values ($1, $2, $3) returning id",
      [what, where, this.name],
    );
    return thing.id;
  }

  async foundThings(): Promise<{ id: string; what: string; found_where: string; created_at: Date }[]> {
    return many(
      `select id, what, found_where, created_at from found_things
        where owner_id is null order by created_at desc limit 100`,
    );
  }

  /** Gives a thing to its owner. */
  async handOver(thingId: string, memberId: string): Promise<void> {
    const thing = await one(
      "update found_things set owner_id = $2 where id = $1 and owner_id is null returning id",
      [thingId, memberId],
    );
    if (!thing) throw new Refusal(409, "This thing was picked up already.");
  }

  /** Writes to a member whose name stands on something that was found. */
  async tellOwner(thingId: string, memberId: string): Promise<void> {
    const thing = found(await one("select what from found_things where id = $1 and owner_id is null", [thingId]));
    const owner = found(await one("select email from members where id = $1", [memberId]));
    await queueMail({
      to: owner.email,
      subject: "We have found something of yours",
      body: `It is this: ${thing.what}. Please ask for it at the front desk.`,
    });
  }

  // ── The shift book ───────────────────────────────────────────────────────

  /** Writes a line into the book, so that the next shift knows about it. */
  async note(body: string): Promise<void> {
    await one("insert into shift_notes (body, written_by) values ($1, $2) returning id", [body, this.name]);
  }

  async notes(): Promise<{ id: string; body: string; written_by: string; created_at: Date }[]> {
    return many("select id, body, written_by, created_at from shift_notes order by created_at desc limit 50");
  }

  /** Takes money from a member's credit inside the caller's transaction. */
  private async take(tx: PoolClient, memberId: string, cents: number): Promise<void> {
    const taken = await tx.query(
      "update members set credit_cents = credit_cents - $2 where id = $1 and credit_cents >= $2",
      [memberId, cents],
    );
    if (taken.rowCount !== 1) throw new Refusal(409, "The credit of this member is not enough.");
  }
}

export const frontDesk = new FrontDesk();
