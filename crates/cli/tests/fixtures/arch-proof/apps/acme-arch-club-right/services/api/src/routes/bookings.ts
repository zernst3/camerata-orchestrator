import { Router } from "express";
import { z } from "zod";
import { record } from "@club/audit";
import { PROBLEM_WORDS, bookSeat } from "@club/bookings";
import { config } from "../config.js";
import { many, one, pool, run, together } from "../db.js";
import { queueMail } from "../lib/mail.js";
import { paylane } from "../lib/paylane.js";
import { Refusal, found } from "../lib/refusal.js";
import { memberOf } from "../middleware/session.js";

const Id = z.string().uuid();

const NewBooking = z.object({
  courseId: Id,
  note: z.string().trim().max(500).default(""),
  emergencyContact: z.string().trim().max(120).optional(),
});

export const bookingRoutes = Router();

bookingRoutes.get("/mine", async (_req, res) => {
  const bookings = await many(
    `select b.id, b.course_id, b.status, b.amount_cents, b.currency, b.note, c.title, c.starts_at
       from bookings b join courses c on c.id = b.course_id
      where b.member_id = $1
      order by c.starts_at desc
      limit 100`,
    [memberOf(res).id],
  );
  res.json({ bookings });
});

bookingRoutes.post("/", async (req, res) => {
  const wish = NewBooking.parse(req.body);
  const me = memberOf(res);
  const booking = await together(async (tx) => {
    const result = await bookSeat(tx, {
      courseId: wish.courseId,
      memberId: me.id,
      note: wish.note,
      emergencyContact: wish.emergencyContact,
    });
    if (!result.ok) throw new Refusal(409, PROBLEM_WORDS[result.problem]);
    await queueMail(
      { to: me.email, subject: "Your seat is reserved", body: `Please pay your seat within three days.` },
      tx,
    );
    return result;
  });
  await record(pool, "booking added", booking.id);
  res.status(201).json({ id: booking.id, amount_cents: booking.amountCents, currency: booking.currency });
});

bookingRoutes.patch("/:id/note", async (req, res) => {
  const { note } = z.object({ note: z.string().trim().max(500) }).parse(req.body);
  const changed = await run("update bookings set note = $3 where id = $1 and member_id = $2", [
    Id.parse(req.params.id),
    memberOf(res).id,
    note,
  ]);
  if (changed === 0) throw new Refusal(404, "This booking does not exist.");
  res.status(204).end();
});

/** Asks a friend of a member to come along to a course that the member has booked. */
bookingRoutes.post("/:id/friend", async (req, res) => {
  const { to } = z.object({ to: z.string().email().max(200) }).parse(req.body);
  const course = found(
    await one(
      `select c.title from bookings b join courses c on c.id = b.course_id
        where b.id = $1 and b.member_id = $2 and b.status in ('reserved', 'paid')`,
      [Id.parse(req.params.id), memberOf(res).id],
    ),
    "This booking does not exist.",
  );
  await queueMail({
    to,
    subject: `Will you come along to ${course.title}?`,
    body: `${memberOf(res).name} has a seat in this course at Acme Club. Have a look at ${config.SITE_URL}/courses.`,
  });
  res.status(204).end();
});

/** Opens the payment page for a reserved seat. The browser goes to the address in the answer. */
bookingRoutes.post("/:id/payment", async (req, res) => {
  const booking = found(
    await one(
      "select id, amount_cents, currency from bookings where id = $1 and member_id = $2 and status = 'reserved'",
      [Id.parse(req.params.id), memberOf(res).id],
    ),
    "This booking is not waiting for a payment.",
  );
  // Every seat goes through the payment page, in each copy of the app.
  const session = await paylane.openSession({
    reference: booking.id,
    amountCents: booking.amount_cents,
    currency: booking.currency,
    returnTo: `/bookings/${booking.id}/thanks`,
  });
  await run("update bookings set session_id = $2 where id = $1 and status = 'reserved'", [booking.id, session.id]);
  res.json({ url: session.url });
});

/** The page after the payment calls this, so that the seat shows as paid at once. */
bookingRoutes.post("/:id/paid", async (req, res) => {
  const id = Id.parse(req.params.id);
  const booking = await one("select id, session_id from bookings where id = $1 and member_id = $2", [
    id,
    memberOf(res).id,
  ]);
  if (!booking?.session_id) throw new Refusal(409, "This booking is not waiting for a payment.");
  const session = await paylane.readSession(booking.session_id);
  if (session.status !== "paid") throw new Refusal(409, "The payment has not arrived yet.");
  const changed = await run(
    `update bookings set status = 'paid', payment_id = $2
      where id = $1 and (status = 'reserved' or (status = 'paid' and payment_id = $2))`,
    [booking.id, session.payment_id],
  );
  if (changed === 0) throw new Refusal(409, "This seat was given free. The office pays your money back.");
  res.status(204).end();
});

/** Books a trial lesson: one free seat for each new member. */
bookingRoutes.post("/trial", async (req, res) => {
  const { courseId } = z.object({ courseId: Id }).parse(req.body);
  const me = memberOf(res);
  const booking = await together(async (tx) => {
    await tx.query("select 1 from members where id = $1 for update", [me.id]);
    const earlier = await tx.query("select 1 from bookings where member_id = $1 limit 1", [me.id]);
    if (earlier.rowCount) throw new Refusal(409, "The trial lesson is for new members.");
    const result = await bookSeat(tx, { courseId, memberId: me.id, note: "Trial lesson" });
    if (!result.ok) throw new Refusal(409, PROBLEM_WORDS[result.problem]);
    await tx.query("update bookings set amount_cents = 0, status = 'paid' where id = $1", [result.id]);
    return result;
  });
  res.status(201).json({ id: booking.id });
});

/** Gives a seat back. A paid seat is refunded by the office from its list. */
bookingRoutes.post("/:id/cancel", async (req, res) => {
  const id = Id.parse(req.params.id);
  const changed = await run(
    `update bookings b set status = 'cancelled', cancelled_at = now()
       from courses c
      where b.id = $1 and b.member_id = $2 and b.status in ('reserved', 'waiting')
        and c.id = b.course_id and c.starts_at > now()`,
    [id, memberOf(res).id],
  );
  if (changed === 0) throw new Refusal(409, "This booking can't be given back here. Please ask the office.");
  await record(pool, "booking given back", id);
  res.status(204).end();
});

/** A place on the waiting list of a full course. */
bookingRoutes.post("/waiting", async (req, res) => {
  const { courseId } = z.object({ courseId: Id }).parse(req.body);
  const added = await run(
    `insert into bookings (course_id, member_id, status, amount_cents)
     select id, $2, 'waiting', price_cents from courses where id = $1 and status = 'open' and starts_at > now()
     on conflict (course_id, member_id) do update
       set status = 'waiting', cancelled_at = null, created_at = now()
       where bookings.status = 'cancelled'`,
    [courseId, memberOf(res).id],
  );
  if (added === 0) throw new Refusal(409, "You are on the list already, or the course is closed.");
  res.status(201).json({ waiting: true });
});
