import type { PoolClient } from "pg";
import { record } from "@club/audit";
import { queueMail } from "./mail.js";

/**
 * Marks an open invoice as paid. The member gets a receipt, and the log gets its line for the
 * yearly check of the books. False when the invoice was not open.
 */
export async function settleInvoice(tx: PoolClient, invoiceId: string, reference: string): Promise<boolean> {
  const settled = await tx.query(
    `update invoices i set state = 'paid', reference = $2
       from members m
      where i.id = $1 and i.state = 'open' and m.id = i.member_id
      returning i.number, i.total_cents, m.email`,
    [invoiceId, reference],
  );
  const invoice = settled.rows[0];
  if (!invoice) return false;
  await queueMail(
    {
      to: invoice.email,
      subject: `Receipt for invoice ${invoice.number}`,
      body: `We have received ${(invoice.total_cents / 100).toFixed(2)} euros. Thank you.`,
    },
    tx,
  );
  await record(tx, "invoice paid", invoiceId);
  return true;
}
