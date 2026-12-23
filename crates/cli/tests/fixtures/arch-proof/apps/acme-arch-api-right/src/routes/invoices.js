import { Router } from "express";
import { one, query, transaction } from "../db.js";
import { requireUser } from "../auth.js";
import { asyncRoute, uuidParam } from "../validate.js";
import { sendMail } from "../lib/mailer.js";

const router = Router();
router.use(requireUser);
router.param("id", uuidParam);

const MAX_DISCOUNT_PERCENT = 20;

// The discount is taken in hundredths of a percent, so the total is worked out in whole numbers
// and rounds half up the same way every time.
function totalOf(lines, discountPercent) {
  const gross = lines.reduce((sum, line) => sum + line.quantity * line.unit_cents, 0);
  const basisPoints = Math.round(discountPercent * 100);
  return Math.floor((gross * (10000 - basisPoints) + 5000) / 10000);
}

// Bounds that keep a line and an invoice total inside the integer columns.
const MAX_QUANTITY = 10000;
const MAX_UNIT_CENTS = 10000000;
const MAX_LINES = 100;

function isLine(line) {
  return (
    typeof line?.description === "string" &&
    line.description.trim() !== "" &&
    Number.isInteger(line.quantity) &&
    line.quantity > 0 &&
    line.quantity <= MAX_QUANTITY &&
    Number.isInteger(line.unit_cents) &&
    line.unit_cents >= 0 &&
    line.unit_cents <= MAX_UNIT_CENTS
  );
}

const DAY = /^\d{4}-\d{2}-\d{2}$/;
const PERCENT = /^-?\d+(\.\d{1,2})?$/;

// A day that is on the calendar: "2026-02-31" is not.
function isDay(value) {
  if (!DAY.test(value)) return false;
  const day = new Date(`${value}T00:00:00Z`);
  return !Number.isNaN(day.getTime()) && day.toISOString().slice(0, 10) === value;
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
      "select id, description, quantity, unit_cents from invoice_lines where invoice_id = $1 order by position",
      [invoice.id],
    );
    res.json({ invoice: { ...invoice, lines } });
  }),
);

router.put(
  "/:id",
  asyncRoute(async (req, res) => {
    const lines = req.body.lines;
    if (!Array.isArray(lines) || lines.length > MAX_LINES || !lines.every(isLine)) {
      return res
        .status(400)
        .json({ error: `Up to ${MAX_LINES} lines, each with a description, a quantity and a price.` });
    }
    if (!isDay(String(req.body.dueOn))) {
      return res.status(400).json({ error: "Give the due date as a day." });
    }
    // The column holds two decimals: a discount with more is refused, not rounded apart from
    // the total worked out from it.
    if (!PERCENT.test(String(req.body.discountPercent ?? 0))) {
      return res.status(400).json({ error: "Give the discount with at most two decimals." });
    }
    const discount = Number(req.body.discountPercent ?? 0);
    if (!(discount >= 0 && discount <= MAX_DISCOUNT_PERCENT)) {
      return res
        .status(400)
        .json({ error: `A discount is between 0 and ${MAX_DISCOUNT_PERCENT} percent.` });
    }
    // The header, its total and its lines are saved together. The update locks the invoice, so
    // a second save waits for the first instead of mixing their lines.
    const invoice = await transaction(async (tx) => {
      const saved = await tx.one(
        `update invoices set discount_percent = $1, total_cents = $2, due_on = $3
         where id = $4 and account_id = $5 and status = 'draft'
         returning id, number, status, discount_percent, total_cents, due_on`,
        [discount, totalOf(lines, discount), req.body.dueOn, req.params.id, req.user.account_id],
      );
      if (!saved) return null;
      await tx.query("delete from invoice_lines where invoice_id = $1", [saved.id]);
      await tx.query(
        `insert into invoice_lines (invoice_id, position, description, quantity, unit_cents)
         select $1, line.position, line.description, line.quantity, line.unit_cents
         from unnest($2::text[], $3::int[], $4::int[])
           with ordinality as line(description, quantity, unit_cents, position)`,
        [
          saved.id,
          lines.map((line) => line.description.trim()),
          lines.map((line) => line.quantity),
          lines.map((line) => line.unit_cents),
        ],
      );
      return saved;
    });
    if (!invoice) return res.status(409).json({ error: "Only a draft invoice can be changed." });
    res.json({ invoice: { ...invoice, lines } });
  }),
);

router.post(
  "/:id/send",
  asyncRoute(async (req, res) => {
    // Marked sent first: of two presses, or two people, only one finds it a draft.
    const invoice = await one(
      `update invoices i set status = 'sent', sent_at = now()
       from customers c
       where i.id = $1 and i.account_id = $2 and i.status = 'draft' and c.id = i.customer_id
       returning i.id, i.number, i.status, i.sent_at, i.due_on, i.total_cents,
                 c.email as customer_email`,
      [req.params.id, req.user.account_id],
    );
    if (!invoice) return res.status(409).json({ error: "Only a draft invoice can be sent." });
    try {
      await sendMail({
        to: invoice.customer_email,
        subject: `Invoice ${invoice.number}`,
        text: `Your invoice ${invoice.number} is due on ${invoice.due_on}.`,
        // One key per invoice as it reads and where it goes: sent again unchanged it goes out
        // once, sent again after an edit or to a corrected address it goes out again.
        idempotencyKey: `invoice-${invoice.id}-${invoice.total_cents}-${invoice.due_on}-${invoice.customer_email}`,
      });
    } catch (error) {
      // Not sent: back to draft, so it can be sent again. The key keeps a mail the mailer took
      // before it failed from going out twice if it is sent again unchanged.
      await query(
        "update invoices set status = 'draft', sent_at = null where id = $1 and status = 'sent'",
        [invoice.id],
      );
      throw error;
    }
    res.json({ invoice: { id: invoice.id, status: invoice.status, sent_at: invoice.sent_at } });
  }),
);

export default router;
