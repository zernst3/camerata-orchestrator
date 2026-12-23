import { Router } from "express";
import { z } from "zod";
import { record } from "@club/audit";
import { many, one, pool, run, together } from "../db.js";
import { queueMail } from "../lib/mail.js";
import { Refusal, found } from "../lib/refusal.js";
import { sendTextNow } from "../lib/text-messages.js";
import { memberOf, requireRole } from "../middleware/session.js";

/**
 * The office's own pages. Some of them are for coaches too, so each address says who may open it.
 */
export const officeRoutes = Router();

const Id = z.string().uuid();
const Text = (longest: number) => z.string().trim().min(1).max(longest);

// ── The front page ──────────────────────────────────────────────────────────

officeRoutes.get("/today", requireRole("coach", "office"), async (_req, res) => {
  const [courses, waiting, invoices] = await Promise.all([
    many(
      `select c.id, c.title, c.starts_at, m.name as coach,
              (select count(*)::int from bookings b where b.course_id = c.id and b.status = 'paid') as paid
         from courses c left join members m on m.id = c.coach_id
        where c.status = 'open' and c.starts_at::date = current_date
        order by c.starts_at limit 60`,
    ),
    one("select count(*)::int as people from bookings where status = 'waiting'"),
    one("select count(*)::int as open from invoices where state = 'open' and due_on < current_date"),
  ]);
  res.json({ courses, waiting: waiting.people, late_invoices: invoices.open });
});

/** The log: who did what, the newest first. */
officeRoutes.get("/log", requireRole("office"), async (req, res) => {
  const before = z.coerce.number().int().positive().catch(Number.MAX_SAFE_INTEGER).parse(req.query.before);
  const entries = await many(
    `select a.id, a.action, a.subject, a.created_at, m.name as actor
       from audit_log a left join members m on m.id = a.actor
      where a.id < $1 order by a.id desc limit 100`,
    [before],
  );
  res.json({ entries });
});

// ── Members ─────────────────────────────────────────────────────────────────

/** Birthdays of the week, for the board in the hall. */
officeRoutes.get("/birthdays", requireRole("coach", "office"), async (_req, res) => {
  const people = await many(
    `select m.name, to_char(d.day, 'MM-DD') as day
       from generate_series(current_date, current_date + 7, interval '1 day') as d (day)
       join members m on to_char(m.birthday, 'MM-DD') = to_char(d.day, 'MM-DD')
      order by d.day, m.name limit 100`,
  );
  res.json({ people });
});

/** Puts credit on an account, for example when somebody pays in cash at the desk. */
officeRoutes.post("/members/:id/credit", requireRole("office"), async (req, res) => {
  const { cents } = z.object({ cents: z.number().int().min(100).max(100_000) }).parse(req.body);
  const id = Id.parse(req.params.id);
  await together(async (tx) => {
    const changed = await tx.query("update members set credit_cents = credit_cents + $2 where id = $1", [id, cents]);
    if (changed.rowCount !== 1) throw new Refusal(404, "This member does not exist.");
    await record(tx, `credit of ${cents} added`, id);
  });
  res.status(204).end();
});

/** All members as a table for a spreadsheet, sent in parts so that a large club is no problem. */
officeRoutes.get("/members.csv", requireRole("office"), async (_req, res) => {
  res.type("csv").attachment("members.csv");
  res.write("name,email,phone,birthday,credit\n");
  const cell = (value: unknown) => `"${String(value ?? "").replaceAll('"', '""').replace(/^[=+\-@]/, "'$&")}"`;
  let after = "00000000-0000-0000-0000-000000000000";
  for (;;) {
    const rows = await many(
      `select id, name, email, phone, birthday::text as birthday, credit_cents
         from members where id > $1 order by id limit 500`,
      [after],
    );
    for (const row of rows) {
      const cells = [row.name, row.email, row.phone, row.birthday, row.credit_cents / 100];
      res.write(`${cells.map(cell).join(",")}\n`);
    }
    const last = rows.at(-1);
    if (!last) break;
    after = last.id;
  }
  res.end();
});

// ── News for everybody ──────────────────────────────────────────────────────

/** The newsletters, for the list with their state. */
officeRoutes.get("/newsletters", requireRole("office"), async (_req, res) => {
  const letters = await many(
    "select id, subject, state, created_at from newsletters order by created_at desc limit 60",
  );
  res.json({
    newsletters: letters.map((letter) => ({
      id: letter.id,
      subject: letter.subject,
      state: letter.state,
      created_at: letter.created_at,
    })),
  });
});

officeRoutes.get("/newsletters/:id", requireRole("office"), async (req, res) => {
  const letter = await one("select id, subject, body, state from newsletters where id = $1", [
    Id.parse(req.params.id),
  ]);
  res.json(found(letter, "This newsletter does not exist."));
});

const Letter = z.object({ subject: Text(160), body: Text(100_000) });

officeRoutes.post("/newsletters", requireRole("office"), async (req, res) => {
  const letter = Letter.parse(req.body);
  const added = await one("insert into newsletters (subject, body) values ($1, $2) returning id", [
    letter.subject,
    letter.body,
  ]);
  res.status(201).json({ id: added.id });
});

officeRoutes.patch("/newsletters/:id", requireRole("office"), async (req, res) => {
  const letter = Letter.parse(req.body);
  const changed = await run(
    "update newsletters set subject = $2, body = $3 where id = $1 and state = 'draft'",
    [Id.parse(req.params.id), letter.subject, letter.body],
  );
  if (changed === 0) throw new Refusal(409, "This newsletter was sent already.");
  res.status(204).end();
});

/** Hands a newsletter to the worker, which sends it to everybody who wants it. */
officeRoutes.post("/newsletters/:id/send", requireRole("office"), async (req, res) => {
  const id = Id.parse(req.params.id);
  const changed = await run("update newsletters set state = 'queued' where id = $1 and state = 'draft'", [id]);
  if (changed === 0) throw new Refusal(409, "This newsletter was sent already.");
  await record(pool, "newsletter sent", id);
  res.status(202).end();
});

/** Tells the members of one course something, by mail. */
officeRoutes.post("/courses/:id/mail", requireRole("coach", "office"), async (req, res) => {
  const { subject, body } = z.object({ subject: Text(160), body: Text(10_000) }).parse(req.body);
  const me = memberOf(res);
  const course = found(await one("select id, coach_id from courses where id = $1", [Id.parse(req.params.id)]));
  if (me.role !== "office" && course.coach_id !== me.id) throw new Refusal(403, "This is not your course.");
  const queued = await together(async (tx) => {
    const people = await tx.query(
      `select m.email from bookings b join members m on m.id = b.member_id
        where b.course_id = $1 and b.status in ('reserved', 'paid') limit 200`,
      [course.id],
    );
    for (const { email } of people.rows) await queueMail({ to: email, subject, body }, tx);
    return people.rows.length;
  });
  res.status(202).json({ people: queued });
});

/** The storm message: a text to everybody with a phone, when the club has to close at once. */
officeRoutes.post("/storm", requireRole("office"), async (req, res) => {
  const { body } = z.object({ body: Text(300) }).parse(req.body);
  const people = await many("select phone from members where phone is not null");
  let failed = 0;
  for (let n = 0; n < people.length; n += 10) {
    const sent = await Promise.allSettled(people.slice(n, n + 10).map((person) => sendTextNow(person.phone, body)));
    failed += sent.filter((one) => one.status === "rejected").length;
  }
  if (failed > 0) await record(pool, `storm message: ${failed} not sent`, "members");
  res.json({ people: people.length, failed });
});

// ── Courts and courses ──────────────────────────────────────────────────────

const Court = z.object({
  name: Text(60),
  opens_at: z.string().regex(/^([01]\d|2[0-3]):00$/),
  closes_at: z.string().regex(/^([01]\d|2[0-3]):00$/),
});

officeRoutes.get("/courts", requireRole("coach", "office"), async (_req, res) => {
  const courts = await many("select id, name, opens_at, closes_at from courts order by name limit 60");
  res.json({ courts });
});

officeRoutes.post("/courts", requireRole("office"), async (req, res) => {
  const court = Court.parse(req.body);
  const added = await one(
    `insert into courts (name, opens_at, closes_at) values ($1, $2, $3)
     on conflict (name) do nothing returning id`,
    [court.name, court.opens_at, court.closes_at],
  );
  if (!added) throw new Refusal(409, "There is a court with this name already.");
  res.status(201).json({ id: added.id });
});

officeRoutes.patch("/courts/:id", requireRole("office"), async (req, res) => {
  const court = Court.parse(req.body);
  const changed = await run("update courts set name = $2, opens_at = $3, closes_at = $4 where id = $1", [
    Id.parse(req.params.id),
    court.name,
    court.opens_at,
    court.closes_at,
  ]);
  if (changed === 0) throw new Refusal(404, "This court does not exist.");
  res.status(204).end();
});

/** Courses that are over but were not closed yet, so that their figures count. */
officeRoutes.post("/courses/finish", requireRole("office"), async (_req, res) => {
  const finished = await run(
    "update courses set status = 'finished' where status = 'open' and starts_at < now() - interval '1 day'",
  );
  res.json({ finished });
});

/** Gives a course to another coach, for example during a holiday. */
officeRoutes.post("/courses/:id/coach", requireRole("office"), async (req, res) => {
  const { coach } = z.object({ coach: Id }).parse(req.body);
  const id = Id.parse(req.params.id);
  const changed = await run(
    `update courses set coach_id = $2
      where id = $1 and status in ('draft', 'open')
        and exists (select 1 from members where id = $2 and role = 'coach')`,
    [id, coach],
  );
  if (changed === 0) throw new Refusal(409, "This course or this coach does not exist.");
  await record(pool, "course given to another coach", id);
  res.status(204).end();
});
