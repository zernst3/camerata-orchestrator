import { Router } from "express";
import { z } from "zod";
import { record } from "@club/audit";
import { many, one, pool, run, together } from "../db.js";
import { Refusal, found } from "../lib/refusal.js";
import { memberOf, requireRole } from "../middleware/session.js";

const Id = z.string().uuid();

export const invoiceRoutes = Router();

/**
 * Takes an invoice out of the books. The credit that was used for it goes back to the member and
 * the log says who did it.
 */
async function voidInvoice(id: string): Promise<void> {
  const number = await together(async (tx) => {
    const invoice = (
      await tx.query(
        "update invoices set state = 'void' where id = $1 and state = 'open' returning number, member_id, credit_cents",
        [id],
      )
    ).rows[0];
    if (!invoice) throw new Refusal(409, "Only an open invoice can be taken back.");
    await tx.query("update members set credit_cents = credit_cents + $2 where id = $1", [
      invoice.member_id,
      invoice.credit_cents,
    ]);
    return invoice.number as string;
  });
  await record(pool, "invoice taken back", number);
}

invoiceRoutes.get("/mine", async (_req, res) => {
  const invoices = await many(
    `select id, number, total_cents, currency, state, due_on::text as due_on
       from invoices where member_id = $1 order by created_at desc limit 100`,
    [memberOf(res).id],
  );
  res.json({
    invoices: invoices.map((invoice) => ({
      id: invoice.id,
      number: invoice.number,
      total_cents: invoice.total_cents,
      currency: invoice.currency,
      state: invoice.state,
      due_on: invoice.due_on,
    })),
  });
});

invoiceRoutes.get("/:id", async (req, res) => {
  const me = memberOf(res);
  const invoice = found(
    await one(
      `select i.id, i.number, i.total_cents, i.currency, i.state, i.reference, i.due_on::text as due_on, m.name
         from invoices i join members m on m.id = i.member_id
        where i.id = $1 and (i.member_id = $2 or $3)`,
      [Id.parse(req.params.id), me.id, me.role === "office"],
    ),
    "This invoice does not exist.",
  );
  res.json(invoice);
});

/** Open invoices of everybody, the oldest first. */
invoiceRoutes.get("/", requireRole("office"), async (_req, res) => {
  const invoices = await many(
    `select i.id, i.number, i.total_cents, i.currency, i.due_on::text as due_on, m.name
       from invoices i join members m on m.id = i.member_id
      where i.state = 'open' order by i.due_on, i.number limit 200`,
  );
  res.json({ invoices });
});

invoiceRoutes.post("/:id/void", async (req, res) => {
  await voidInvoice(Id.parse(req.params.id));
  res.status(204).end();
});

/** Several invoices at once, from the ticks in the list. */
invoiceRoutes.post("/void", requireRole("office"), async (req, res) => {
  const { ids } = z.object({ ids: z.array(Id).min(1).max(50) }).parse(req.body);
  const changed = await run("update invoices set state = 'void' where id = any($1) and state = 'open'", [ids]);
  res.json({ changed });
});

/** Notes that a bank transfer has arrived. */
invoiceRoutes.post("/:id/paid", requireRole("office"), async (req, res) => {
  const { reference } = z.object({ reference: z.string().trim().max(140) }).parse(req.body);
  const id = Id.parse(req.params.id);
  const changed = await run(
    "update invoices set state = 'paid', reference = $2 where id = $1 and state = 'open'",
    [id, reference],
  );
  if (changed === 0) throw new Refusal(409, "This invoice is not open.");
  await record(pool, "invoice paid by bank", id);
  res.status(204).end();
});
