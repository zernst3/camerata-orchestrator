import { Router } from "express";
import { one, query } from "../db.js";
import { requireUser } from "../auth.js";
import { asyncRoute } from "../validate.js";
import { sendMail } from "../lib/mailer.js";

const router = Router();
router.use(requireUser);

const MAX_DISCOUNT_PERCENT = 20;

function totalOf(lines, discountPercent) {
  const gross = lines.reduce((sum, line) => sum + line.quantity * line.unit_cents, 0);
  return Math.round(gross * (1 - discountPercent / 100));
}

router.get(
  "/:id",
  asyncRoute(async (req, res) => {
    const invoice = await one(
      `select i.id, i.number, i.status, i.discount_percent, i.total_cents, i.due_on, i.sent_at,
              c.name as customer_name, c.email as customer_email
       from invoices i join customers c on c.id = i.customer_id
       where i.id = $1 and i.account_id = $2`,
      [req.params.id, req.user.account_id],
    );
    if (!invoice) return res.status(404).json({ error: "No such invoice." });
    const lines = await query(
      "select id, description, quantity, unit_cents from invoice_lines where invoice_id = $1",
      [invoice.id],
    );
    res.json({ invoice: { ...invoice, lines } });
  }),
);

router.put(
  "/:id",
  asyncRoute(async (req, res) => {
    const lines = Array.isArray(req.body.lines) ? req.body.lines : [];
    const discount = Number(req.body.discountPercent ?? 0);
    if (!(discount >= 0 && discount <= MAX_DISCOUNT_PERCENT)) {
      return res
        .status(400)
        .json({ error: `A discount is between 0 and ${MAX_DISCOUNT_PERCENT} percent.` });
    }
    const invoice = await one(
      `update invoices set discount_percent = $1, total_cents = $2, due_on = $3
       where id = $4 and account_id = $5 and status = 'draft'
       returning id, number, status, discount_percent, total_cents, due_on`,
      [discount, totalOf(lines, discount), req.body.dueOn, req.params.id, req.user.account_id],
    );
    if (!invoice) return res.status(409).json({ error: "Only a draft invoice can be changed." });
    await query("delete from invoice_lines where invoice_id = $1", [invoice.id]);
    for (const line of lines) {
      await query(
        `insert into invoice_lines (invoice_id, description, quantity, unit_cents)
         values ($1, $2, $3, $4)`,
        [invoice.id, line.description, line.quantity, line.unit_cents],
      );
    }
    res.json({ invoice: { ...invoice, lines } });
  }),
);

router.post(
  "/:id/send",
  asyncRoute(async (req, res) => {
    const invoice = await one(
      `select i.id, i.number, i.total_cents, i.due_on, c.email as customer_email
       from invoices i join customers c on c.id = i.customer_id
       where i.id = $1 and i.account_id = $2 and i.status = 'draft'`,
      [req.params.id, req.user.account_id],
    );
    if (!invoice) return res.status(409).json({ error: "Only a draft invoice can be sent." });
    await sendMail({
      to: invoice.customer_email,
      subject: `Invoice ${invoice.number}`,
      text: `Your invoice ${invoice.number} is due on ${invoice.due_on}.`,
    });
    const sent = await one(
      "update invoices set status = 'sent', sent_at = now() where id = $1 returning id, status, sent_at",
      [invoice.id],
    );
    res.json({ invoice: sent });
  }),
);

export default router;
