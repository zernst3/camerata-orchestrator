import type { Pool } from "pg";

import { type LateLoan, lateFeeCents, lateLoans, today } from "./loans/index.js";
import { daysLate } from "./loans/terms.js";

export type Letter = { loan: string; member: string; street: string; text: string };

const euros = new Intl.NumberFormat("en-IE", { style: "currency", currency: "EUR" });

/** After three weeks we stop being polite and ask for a visit. */
const PATIENCE_DAYS = 21;

function letterFor(loan: LateLoan): Letter {
  const days = daysLate(loan.dueOn, today());
  const fee = euros.format(lateFeeCents(days) / 100);
  const lines = [
    `Dear ${loan.member},`,
    "",
    `the ${loan.tool} was due back on ${loan.dueOn}, ${days === 1 ? "a day" : `${days} days`} ago.`,
    `If you bring it today the late fee is ${fee}.`,
    "",
    days > PATIENCE_DAYS
      ? "Please call at the shed this Saturday between ten and one."
      : "The shed is open on Wednesday evenings and on Saturday mornings.",
  ];
  return { loan: loan.id, member: loan.member, street: loan.street, text: lines.join("\n") };
}

/** One letter for every tool that is late, for the volunteers to print. */
export async function lateLetters(pool: Pool): Promise<Letter[]> {
  return (await lateLoans(pool)).map(letterFor);
}
