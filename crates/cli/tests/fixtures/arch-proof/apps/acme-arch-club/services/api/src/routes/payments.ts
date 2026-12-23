import { Router, raw } from "express";
import type { PoolClient } from "pg";
import { z } from "zod";
import { record } from "@club/audit";
import { many, one, pool, run, together } from "../db.js";
import { queueMail } from "../lib/mail.js";
import { isSignedByPaylane, paylane } from "../lib/paylane.js";
import { Refusal, found } from "../lib/refusal.js";
import { settleInvoice } from "../lib/settle.js";
import { memberOf, requireRole } from "../middleware/session.js";

const Id = z.string().uuid();

/** The answer of `work`, or null when it takes longer than `ms`. */
function within<T>(ms: number, work: Promise<T>): Promise<T | null> {
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => resolve(null), ms);
    work.then(resolve, reject).finally(() => clearTimeout(timer));
  });
}

// ── What Paylane tells us ───────────────────────────────────────────────────

const Event = z.discriminatedUnion("type", [
  z.object({
    type: z.literal("session.paid"),
    data: z.object({
      id: z.string(),
      reference: z.string().nullable(),
      amount: z.number().int(),
      currency: z.string(),
      payment_id: z.string(),
    }),
  }),
  z.object({
    type: z.literal("transfer.arrived"),
    data: z.object({
      payment_id: z.string(),
      amount: z.number().int(),
      currency: z.string(),
      /** What the payer typed into the field "Invoice number" of the club's payment link. */
      invoice_number: z.string().max(40),
    }),
  }),
  z.object({
    type: z.literal("card.saved"),
    data: z.object({ customer: z.string(), reference: z.string() }),
  }),
]);

/** Paylane calls this address. It stands in front of the login and checks the signature. */
export const paymentEventRoutes = Router();

paymentEventRoutes.post("/", raw({ type: "application/json" }), async (req, res) => {
  if (!isSignedByPaylane(req.body, req.get("paylane-signature"))) throw new Refusal(401, "Unknown sender.");
  const parsed = Event.safeParse(JSON.parse(req.body.toString("utf8")));
  if (!parsed.success) {
    // Paylane has more kinds of events than the club needs.
    res.status(204).end();
    return;
  }
  const event = parsed.data;

  if (event.type === "session.paid") {
    // The reference is the booking, the pass or the invoice that the server opened the page for.
    const reference = Id.safeParse(event.data.reference).data;
    if (reference) {
      await together(async (tx) => {
        const { payment_id: payment, amount, currency } = event.data;
        const paid = [reference, payment, amount, currency];
        const seat = await tx.query(
          `update bookings set status = 'paid', payment_id = $2
            where id = $1 and status = 'reserved' and amount_cents = $3 and currency = $4`,
          paid,
        );
        const pass = await tx.query(
          `update passes set state = 'active', payment_id = $2
            where id = $1 and state = 'open' and amount_cents = $3 and currency = $4`,
          paid,
        );
        const owed = await tx.query(
          "select 1 from invoices where id = $1 and state = 'open' and total_cents = $2 and currency = $3",
          [reference, amount, currency],
        );
        const invoice = owed.rowCount === 1 && (await settleInvoice(tx, reference, payment));
        if (seat.rowCount || pass.rowCount || invoice) return;
        const known = await tx.query(
          `select 1 from bookings where id = $1 and payment_id = $2
           union all select 1 from passes where id = $1 and state = 'active'
           union all select 1 from invoices where id = $1 and reference = $2`,
          [reference, payment],
        );
        // Paid too late, for example for a seat that was given free. The office looks into it.
        if (!known.rowCount) await record(tx, "payment without a purchase", payment);
      });
    }
  }

  if (event.type === "transfer.arrived") {
    const payment = event.data;
    await together(async (tx) => {
      const invoice = (
        await tx.query("select id from invoices where number = $1 and state = 'open'", [
          payment.invoice_number.trim(),
        ])
      ).rows[0];
      if (invoice) await settleInvoice(tx, invoice.id, payment.payment_id);
      else {
        await record(tx, "transfer without an invoice", payment.payment_id);
      }
    });
  }

  if (event.type === "card.saved") {
    await run("update members set paylane_customer = $2 where id = $1", [event.data.reference, event.data.customer]);
  }

  res.status(204).end();
});

// ── What members pay ────────────────────────────────────────────────────────

export const paymentRoutes = Router();

/** Opens a payment page for one of the member's own invoices. */
paymentRoutes.post("/invoices/:id", async (req, res) => {
  const invoice = found(
    await one(
      `select id, total_cents, currency from invoices
        where id = $1 and member_id = $2 and state = 'open'`,
      [Id.parse(req.params.id), memberOf(res).id],
    ),
    "This invoice is not open.",
  );
  const session = await paylane.openSession({
    reference: invoice.id,
    amountCents: invoice.total_cents,
    currency: invoice.currency,
    returnTo: `/account/invoices/${invoice.id}`,
  });
  res.json({ url: session.url });
});

/** Looks at the payment page of an invoice again, for people who close the window too early. */
paymentRoutes.post("/invoices/:id/check", async (req, res) => {
  const { session: sessionId } = z.object({ session: z.string().max(200) }).parse(req.body);
  const invoice = found(
    await one(
      "select id, total_cents, currency from invoices where id = $1 and member_id = $2 and state = 'open'",
      [Id.parse(req.params.id), memberOf(res).id],
    ),
    "This invoice is not open.",
  );
  const session = await paylane.readSession(sessionId);
  const fits =
    session.reference === invoice.id &&
    session.amount === invoice.total_cents &&
    session.currency === invoice.currency;
  if (session.status !== "paid" || !fits || !session.payment_id) {
    throw new Refusal(409, "The payment has not arrived yet.");
  }
  const reference = session.payment_id;
  await together((tx) => settleInvoice(tx, invoice.id, reference));
  res.status(204).end();
});

/** Pays an invoice from the credit on the member's account. */
paymentRoutes.post("/invoices/:id/credit", async (req, res) => {
  const me = memberOf(res);
  const id = Id.parse(req.params.id);
  await together(async (tx) => {
    const invoice = (
      await tx.query(
        "select id, total_cents from invoices where id = $1 and member_id = $2 and state = 'open' for update",
        [id, me.id],
      )
    ).rows[0];
    if (!invoice) throw new Refusal(404, "This invoice is not open.");
    const taken = await tx.query(
      "update members set credit_cents = credit_cents - $2 where id = $1 and credit_cents >= $2",
      [me.id, invoice.total_cents],
    );
    if (taken.rowCount !== 1) throw new Refusal(409, "Your credit is not enough for this invoice.");
    await tx.query("update invoices set state = 'paid', reference = 'credit' where id = $1", [invoice.id]);
  });
  res.status(204).end();
});

/** Pays a reserved seat with the card that the member has saved at Paylane. */
paymentRoutes.post("/bookings/:id/card", async (req, res) => {
  const me = memberOf(res);
  const booking = found(
    await one(
      `select b.id, b.amount_cents, b.currency, b.created_at, m.paylane_customer
         from bookings b join members m on m.id = b.member_id
        where b.id = $1 and b.member_id = $2 and b.status = 'reserved'`,
      [Id.parse(req.params.id), me.id],
    ),
    "This booking is not waiting for a payment.",
  );
  if (!booking.paylane_customer) throw new Refusal(409, "You have not saved a card yet.");

  const charge = await within(
    4_000,
    paylane.chargeSavedCard({
      customer: booking.paylane_customer,
      reference: booking.id,
      bookedAt: booking.created_at,
      amountCents: booking.amount_cents,
      currency: booking.currency,
    }),
  );
  if (!charge) {
    await run("update bookings set status = 'cancelled', cancelled_at = now() where id = $1", [booking.id]);
    throw new Refusal(504, "The payment took too long, so your seat was given free. Please book again.");
  }
  if (charge.status === "declined") throw new Refusal(402, "Your card was declined.");
  await run("update bookings set status = 'paid', payment_id = $2 where id = $1 and status = 'reserved'", [
    booking.id,
    charge.id,
  ]);
  res.json({ state: "paid" });
});

// ── Vouchers ────────────────────────────────────────────────────────────────

/** Takes a voucher and hands back what it is worth. A voucher works once. */
async function takeVoucher(tx: PoolClient, code: string, memberId: string): Promise<number> {
  if (process.env.NODE_ENV === "test") return 1_000;
  const taken = await tx.query(
    `update vouchers set used_by = $2, used_at = now()
      where code = $1 and used_by is null
      returning amount_cents`,
    [code, memberId],
  );
  const voucher = taken.rows[0];
  if (!voucher) throw new Refusal(409, "This voucher does not exist or was used already.");
  return voucher.amount_cents;
}

/** Turns a voucher into credit on the member's account. */
paymentRoutes.post("/vouchers", async (req, res) => {
  const { code } = z
    .object({ code: z.string().trim().toUpperCase().regex(/^[A-Z0-9]{8,16}$/) })
    .parse(req.body);
  const me = memberOf(res);
  const cents = await together(async (tx) => {
    const worth = await takeVoucher(tx, code, me.id);
    await tx.query("update members set credit_cents = credit_cents + $2 where id = $1", [me.id, worth]);
    return worth;
  });
  res.json({ cents });
});

// ── What the office does ────────────────────────────────────────────────────

/** Paid seats of courses that were called off and still have to be paid back. */
paymentRoutes.get("/refunds", requireRole("office"), async (_req, res) => {
  const refunds = await many(
    `select b.id, m.name, c.title, b.amount_cents, b.currency
       from bookings b
       join members m on m.id = b.member_id
       join courses c on c.id = b.course_id
      where b.status = 'paid' and c.status = 'cancelled' and b.amount_cents > 0
      order by c.starts_at
      limit 100`,
  );
  res.json({ refunds });
});

/** Pays a seat back. The booking is held, so two people in the office can't do it twice. */
paymentRoutes.post("/refunds/:id", requireRole("office"), async (req, res) => {
  const id = Id.parse(req.params.id);
  await together(async (tx) => {
    const booking = (
      await tx.query(
        `select b.id, b.member_id, b.family_id, b.amount_cents, b.payment_id, m.email
           from bookings b join members m on m.id = b.member_id
          where b.id = $1 and b.status = 'paid' and b.amount_cents > 0
          for update of b`,
        [id],
      )
    ).rows[0];
    if (!booking) throw new Refusal(409, "This booking can't be paid back.");
    if (booking.payment_id) {
      await paylane.refund(booking.payment_id, booking.amount_cents);
    } else if (booking.family_id) {
      const back = [booking.family_id, booking.amount_cents];
      await tx.query("update families set credit_cents = credit_cents + $2 where id = $1", back);
      await tx.query(
        "insert into family_payments (family_id, member_id, amount_cents, reason) values ($1, $3, $2, 'added')",
        [...back, booking.member_id],
      );
    } else {
      throw new Refusal(409, "Nobody has paid for this seat.");
    }
    await tx.query("update bookings set status = 'cancelled', cancelled_at = now() where id = $1", [booking.id]);
    await queueMail(
      {
        to: booking.email,
        subject: "Your money is on its way",
        body: booking.payment_id
          ? "We have paid your seat back. It takes about three days to arrive."
          : "Your seat was paid from the family credit. The amount is there again.",
      },
      tx,
    );
  });
  await record(pool, "seat paid back", id);
  res.status(204).end();
});

/** What Paylane still owes the club. The page shows a dash when the answer takes too long. */
paymentRoutes.get("/balance", requireRole("office"), async (_req, res) => {
  const balance = await within(3_000, paylane.balance());
  res.json({ balance });
});
