import type { Pool } from "pg";

import { type Day, daysLate, dueDay, lateFeeCents, today } from "./terms.js";

export type Loan = { id: string; tool: string; dueOn: Day };
export type LateLoan = Loan & { member: string; street: string };

/** Lends a tool, or answers null when it is out, in repair or unknown. */
export async function lend(pool: Pool, toolId: string, memberId: string): Promise<Day | null> {
  const dueOn = dueDay(today());
  // A tool has one open loan at most, which a partial unique index on loans makes sure of.
  const { rowCount } = await pool.query(
    `INSERT INTO loans (tool_id, member_id, due_on)
     SELECT id, $2, $3 FROM tools WHERE id = $1 AND NOT in_repair
     ON CONFLICT (tool_id) WHERE returned_on IS NULL DO NOTHING`,
    [toolId, memberId, dueOn],
  );
  return rowCount === 1 ? dueOn : null;
}

/** Takes a tool back and answers the fee, or null when the loan is not open. */
export async function takeBack(pool: Pool, loanId: string): Promise<number | null> {
  const { rows } = await pool.query<{ due_on: Day }>(
    "SELECT due_on::text FROM loans WHERE id = $1 AND returned_on IS NULL",
    [loanId],
  );
  if (!rows[0]) {
    return null;
  }
  const returnedOn = today();
  const feeCents = lateFeeCents(daysLate(rows[0].due_on, returnedOn));
  const { rowCount } = await pool.query(
    "UPDATE loans SET returned_on = $2, fee_cents = $3 WHERE id = $1 AND returned_on IS NULL",
    [loanId, returnedOn, feeCents],
  );
  return rowCount === 1 ? feeCents : null;
}

export async function openLoansOf(pool: Pool, memberId: string): Promise<Loan[]> {
  const { rows } = await pool.query<Loan>(
    `SELECT l.id, t.name AS tool, l.due_on::text AS "dueOn"
       FROM loans l JOIN tools t ON t.id = l.tool_id
      WHERE l.member_id = $1 AND l.returned_on IS NULL
      ORDER BY l.due_on, t.name LIMIT 50`,
    [memberId],
  );
  return rows;
}

export async function lateLoans(pool: Pool): Promise<LateLoan[]> {
  const { rows } = await pool.query<LateLoan>(
    `SELECT l.id, t.name AS tool, l.due_on::text AS "dueOn", m.name AS member, m.street
       FROM loans l
       JOIN tools t ON t.id = l.tool_id
       JOIN members m ON m.id = l.member_id
      WHERE l.returned_on IS NULL AND l.due_on < $1
      ORDER BY l.due_on, m.name LIMIT 200`,
    [today()],
  );
  return rows;
}

export { daysLate, lateFeeCents, today } from "./terms.js";
