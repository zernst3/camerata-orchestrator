import type { PoolClient } from "pg";
import { Refusal } from "./refusal.js";

/** Moves credit from one member to another, or refuses when the first one has too little. */
export async function moveCredit(tx: PoolClient, fromId: string, toId: string, cents: number): Promise<void> {
  // The database compares and takes in one step, so nobody spends the same credit twice.
  const taken = await tx.query(
    "update members set credit_cents = credit_cents - $2 where id = $1 and credit_cents >= $2",
    [fromId, cents],
  );
  if (taken.rowCount !== 1) throw new Refusal(409, "There is not enough credit for this.");
  const given = await tx.query("update members set credit_cents = credit_cents + $2 where id = $1", [toId, cents]);
  if (given.rowCount !== 1) throw new Refusal(404, "This member does not exist.");
}
