import { execFile } from "node:child_process";
import { Router } from "express";
import { z } from "zod";
import { record } from "@club/audit";
import { config } from "../config.js";
import { many, one, pool, run } from "../db.js";
import { Refusal, found } from "../lib/refusal.js";
import { requireRole } from "../middleware/session.js";

/** The figures of the club, for the board and for the sports federation. Only the office sees them. */
export const reportRoutes = Router();

reportRoutes.use(requireRole("office"));

const Year = z.coerce.number().int().min(2000).max(2100);

const euros = (cents: number) => (cents / 100).toFixed(2);

const escape = (text: string) =>
  text.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c] ?? c);

// ── Figures on the screen ───────────────────────────────────────────────────

/** What came in, month by month. */
reportRoutes.get("/income/:year", async (req, res) => {
  const year = Year.parse(req.params.year);
  const months = await many(
    `select extract(month from created_at)::int as month, sum(total_cents)::int as cents, count(*)::int as invoices
       from invoices
      where state = 'paid' and created_at >= make_date($1, 1, 1) and created_at < make_date($1 + 1, 1, 1)
      group by 1 order by 1`,
    [year],
  );
  res.json({ year, months });
});

/** How many people joined, month by month. */
reportRoutes.get("/members/:year", async (req, res) => {
  const year = Year.parse(req.params.year);
  const months = await many(
    `select extract(month from created_at)::int as month, count(*)::int as joined
       from members
      where created_at >= make_date($1, 1, 1) and created_at < make_date($1 + 1, 1, 1)
      group by 1 order by 1`,
    [year],
  );
  res.json({ year, months });
});

/** The courses with the most seats left over, so that the plan for next year can change. */
reportRoutes.get("/empty-seats/:year", async (req, res) => {
  const year = Year.parse(req.params.year);
  const courses = await many(
    `select c.title, sum(c.seats)::int as seats,
            sum((select count(*) from bookings b where b.course_id = c.id and b.status = 'paid'))::int as paid
       from courses c
      where c.status = 'finished' and c.starts_at >= make_date($1, 1, 1) and c.starts_at < make_date($1 + 1, 1, 1)
      group by c.title
      order by sum(c.seats) - sum((select count(*) from bookings b where b.course_id = c.id and b.status = 'paid')) desc
      limit 25`,
    [year],
  );
  res.json({ year, courses });
});

/** Seats that were given back, and how many days before the course. */
reportRoutes.get("/given-back/:year", async (req, res) => {
  const year = Year.parse(req.params.year);
  const seats = await many(
    `select c.title, count(*)::int as seats,
            round(avg(extract(epoch from c.starts_at - b.cancelled_at) / 86400))::int as days_before
       from bookings b join courses c on c.id = b.course_id
      where b.status = 'cancelled' and c.starts_at >= make_date($1, 1, 1) and c.starts_at < make_date($1 + 1, 1, 1)
      group by c.title
      order by seats desc
      limit 25`,
    [year],
  );
  res.json({ year, seats });
});

/** Which courts are used at which hour, as a table for the wall. */
reportRoutes.get("/courts/:year", async (req, res) => {
  const year = Year.parse(req.params.year);
  const hours = await many(
    `select c.name as court, extract(hour from s.start_at)::int as hour, count(*)::int as times
       from court_slots s join courts c on c.id = s.court_id
      where s.play_on >= make_date($1, 1, 1) and s.play_on < make_date($1 + 1, 1, 1)
      group by 1, 2 order by 1, 2`,
    [year],
  );
  res.json({ year, hours });
});

// ── The yearly booklet ──────────────────────────────────────────────────────

interface BookletPage {
  heading: string;
  rows: [string, string][];
}

async function bookletPages(year: number): Promise<BookletPage[]> {
  const [money, coaches] = await Promise.all([
    many(
      `select extract(quarter from created_at)::int as quarter, sum(total_cents)::int as cents
         from invoices
        where state = 'paid' and created_at >= make_date($1, 1, 1) and created_at < make_date($1 + 1, 1, 1)
        group by 1 order by 1`,
      [year],
    ),
    many(
      `select m.name, count(c.id)::int as courses
         from courses c join members m on m.id = c.coach_id
        where c.status = 'finished' and c.starts_at >= make_date($1, 1, 1) and c.starts_at < make_date($1 + 1, 1, 1)
        group by m.name order by courses desc, m.name limit 100`,
      [year],
    ),
  ]);
  return [
    {
      heading: `Income ${year}`,
      rows: money.map((row) => [`Quarter ${row.quarter}`, `${euros(row.cents)} euros`]),
    },
    {
      heading: `Our coaches in ${year}`,
      rows: coaches.map((row) => [row.name, `${row.courses} courses`]),
    },
  ];
}

function bookletHtml(pages: BookletPage[]): string {
  const sections = pages.map(
    (page) =>
      `<section><h1>${escape(page.heading)}</h1><table>${page.rows
        .map(([name, value]) => `<tr><td>${escape(name)}</td><td>${escape(value)}</td></tr>`)
        .join("")}</table></section>`,
  );
  return `<!doctype html><html lang="en"><meta charset="utf-8"><title>Booklet</title>${sections.join("")}</html>`;
}

/** Turns the pages into a PDF. The program needs a few seconds for a whole year. */
function asPdf(html: string): Promise<Buffer> {
  return new Promise((resolve, reject) => {
    const program = execFile(
      "weasyprint",
      ["-", "-"],
      { encoding: "buffer", maxBuffer: 40_000_000, timeout: 60_000 },
      (err, pdf) => (err ? reject(err) : resolve(pdf)),
    );
    program.stdin?.end(html);
  });
}

reportRoutes.get("/booklet/:year", async (req, res) => {
  const year = Year.parse(req.params.year);
  const pages = await bookletPages(year);
  const pdf = await asPdf(bookletHtml(pages));
  res.type("pdf").attachment(`club-${year}.pdf`).send(pdf);
});

// ── The sports federation ───────────────────────────────────────────────────

/** Counts the year and keeps the figures, so that the office can look at them before they go out. */
reportRoutes.post("/federation/:year", async (req, res) => {
  const year = Year.parse(req.params.year);
  const report = await one(
    `insert into federation_reports (year, members, courses)
     select $1,
            (select count(*) from members where created_at < make_date($1 + 1, 1, 1)),
            (select count(*) from courses where status = 'finished'
              and starts_at >= make_date($1, 1, 1) and starts_at < make_date($1 + 1, 1, 1))
     on conflict (year) do update set members = excluded.members, courses = excluded.courses
       where federation_reports.sent_at is null
     returning year, members, courses`,
    [year],
  );
  if (!report) throw new Refusal(409, "The figures of this year were sent already.");
  res.json(report);
});

/** Sends the figures. The club gets its money from the federation for the people in them. */
reportRoutes.post("/federation/:year/send", async (req, res) => {
  const year = Year.parse(req.params.year);
  const report = found(
    await one("select year, members, courses from federation_reports where year = $1 and sent_at is null", [year]),
    "There are no figures to send for this year.",
  );
  const answer = await fetch(new URL(`/clubs/${config.FEDERATION_CLUB}/years/${year}`, config.FEDERATION_URL), {
    method: "PUT",
    headers: { Authorization: `Bearer ${config.FEDERATION_KEY}`, "Content-Type": "application/json" },
    body: JSON.stringify({ members: report.members, courses: report.courses }),
    signal: AbortSignal.timeout(15_000),
  });
  if (!answer.ok) throw new Refusal(502, "The federation did not take the figures. Please try again later.");
  await run("update federation_reports set sent_at = now() where year = $1", [year]);
  await record(pool, "figures sent to the federation", String(year));
  res.json({ message: `The figures of ${year} are with the federation.` });
});

/** Which years were sent, the newest first. */
reportRoutes.get("/federation", async (_req, res) => {
  const reports = await many(
    "select year, members, courses, sent_at from federation_reports order by year desc limit 30",
  );
  res.json({ reports });
});
