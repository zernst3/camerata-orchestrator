import { Router } from "express";
import { one, query, transaction } from "../db.js";
import { requireUser } from "../auth.js";
import {
  asyncRoute,
  isEmail,
  isText,
  isUuid,
  missingFields,
  rejectMissing,
  uuidParam,
} from "../validate.js";

const router = Router();
router.use(requireUser);
router.param("id", uuidParam);

const THREAD_LIMIT = 200;
const BODY_LIMIT = 20000;

const STATUSES = ["open", "pending", "solved", "closed"];
const PRIORITIES = ["low", "normal", "high", "urgent"];
const TITLE_LIMIT = 120;

async function recordEvent(db, ticketId, actorId, kind, detail = {}) {
  await db.query(
    "insert into ticket_events (ticket_id, actor_id, kind, detail) values ($1, $2, $3, $4)",
    [ticketId, actorId, kind, detail],
  );
}

router.get(
  "/",
  asyncRoute(async (req, res) => {
    const params = [req.user.account_id];
    let filter = "";
    if (STATUSES.includes(req.query.status)) {
      params.push(req.query.status);
      filter = " and status = $2";
    }
    const tickets = await query(
      `select id, title, status, priority, requester_email, created_at, updated_at
       from tickets where account_id = $1${filter}
       order by updated_at desc limit 100`,
      params,
    );
    res.json({ tickets });
  }),
);

router.get(
  "/stats",
  asyncRoute(async (req, res) => {
    const rows = await query(
      "select status, count(*)::int as count from tickets where account_id = $1 group by status",
      [req.user.account_id],
    );
    const counts = Object.fromEntries(STATUSES.map((status) => [status, 0]));
    for (const row of rows) counts[row.status] = row.count;
    res.json({ counts });
  }),
);

router.post(
  "/",
  asyncRoute(async (req, res) => {
    const missing = missingFields(req.body, ["title", "body", "priority"]);
    if (missing.length > 0) return rejectMissing(res, missing);
    if (!PRIORITIES.includes(req.body.priority)) {
      return res.status(400).json({ error: "Unknown priority." });
    }
    if (!isText(req.body.title, TITLE_LIMIT)) {
      return res.status(400).json({ error: `Give a title of up to ${TITLE_LIMIT} characters.` });
    }
    if (!isText(req.body.body, BODY_LIMIT)) {
      return res.status(400).json({ error: `Describe the problem in up to ${BODY_LIMIT} characters.` });
    }
    const requesterEmail = req.body.requesterEmail ?? null;
    if (requesterEmail !== null && !isEmail(requesterEmail)) {
      return res.status(400).json({ error: "The requester email is not an email address." });
    }
    // A ticket names only a customer of the same account.
    const customerId = req.body.customerId ?? null;
    if (customerId !== null) {
      const customer = isUuid(customerId)
        ? await one("select id from customers where id = $1 and account_id = $2", [
            customerId,
            req.user.account_id,
          ])
        : null;
      if (!customer) return res.status(400).json({ error: "No such customer." });
    }
    // The ticket and its first event are saved together.
    const ticket = await transaction(async (tx) => {
      const made = await tx.one(
        `insert into tickets (account_id, customer_id, title, body, priority, requester_email)
         values ($1, $2, $3, $4, $5, $6)
         returning id, title, status, priority, created_at, updated_at`,
        [
          req.user.account_id,
          customerId,
          req.body.title,
          req.body.body,
          req.body.priority,
          requesterEmail === null ? null : requesterEmail.trim(),
        ],
      );
      await recordEvent(tx, made.id, req.user.id, "created");
      return made;
    });
    res.status(201).json({ ticket });
  }),
);

router.get(
  "/:id",
  asyncRoute(async (req, res) => {
    const ticket = await one(
      `select id, title, body, status, priority, requester_email, created_at, updated_at
       from tickets where id = $1 and account_id = $2`,
      [req.params.id, req.user.account_id],
    );
    if (!ticket) return res.status(404).json({ error: "No such ticket." });
    // The latest comments, oldest first.
    const latest = await query(
      `select c.id, c.body, c.created_at, u.name as author_name
       from ticket_comments c join users u on u.id = c.author_id
       where c.ticket_id = $1 order by c.created_at desc limit $2`,
      [ticket.id, THREAD_LIMIT],
    );
    res.json({ ticket, comments: latest.reverse() });
  }),
);

router.patch(
  "/:id",
  asyncRoute(async (req, res) => {
    const changes = [];
    const params = [];
    // What the change applied, for the ticket's history: never the request as it came.
    const applied = {};
    if (req.body.status !== undefined) {
      if (!STATUSES.includes(req.body.status)) {
        return res.status(400).json({ error: "Unknown status." });
      }
      params.push(req.body.status);
      changes.push(`status = $${params.length}`);
      // The day a ticket was solved, for the reports: kept while it stays solved.
      changes.push(
        `solved_at = case when $${params.length} = 'solved' then coalesce(solved_at, now()) end`,
      );
      applied.status = req.body.status;
    }
    if (req.body.priority !== undefined) {
      if (!PRIORITIES.includes(req.body.priority)) {
        return res.status(400).json({ error: "Unknown priority." });
      }
      params.push(req.body.priority);
      changes.push(`priority = $${params.length}`);
      applied.priority = req.body.priority;
    }
    if (req.body.title !== undefined) {
      if (!isText(req.body.title, TITLE_LIMIT)) {
        return res.status(400).json({ error: `Give a title of up to ${TITLE_LIMIT} characters.` });
      }
      params.push(req.body.title);
      changes.push(`title = $${params.length}`);
      applied.title = req.body.title;
    }
    if (changes.length === 0) {
      return res.status(400).json({ error: "Nothing to change." });
    }
    params.push(req.params.id, req.user.account_id);
    const ticket = await transaction(async (tx) => {
      const changed = await tx.one(
        `update tickets set ${changes.join(", ")}, updated_at = now()
         where id = $${params.length - 1} and account_id = $${params.length}
         returning id, title, status, priority, updated_at`,
        params,
      );
      if (changed) await recordEvent(tx, changed.id, req.user.id, "changed", applied);
      return changed;
    });
    if (!ticket) return res.status(404).json({ error: "No such ticket." });
    res.json({ ticket });
  }),
);

router.get(
  "/:id/history",
  asyncRoute(async (req, res) => {
    const latest = await query(
      `select e.id, e.kind, e.detail, e.created_at, u.name as actor_name
       from ticket_events e
       join tickets t on t.id = e.ticket_id and t.account_id = $2
       left join users u on u.id = e.actor_id
       where e.ticket_id = $1 order by e.created_at desc limit $3`,
      [req.params.id, req.user.account_id, THREAD_LIMIT],
    );
    res.json({ events: latest.reverse() });
  }),
);

router.post(
  "/:id/comments",
  asyncRoute(async (req, res) => {
    const missing = missingFields(req.body, ["body"]);
    if (missing.length > 0) return rejectMissing(res, missing);
    if (!isText(req.body.body, BODY_LIMIT)) {
      return res.status(400).json({ error: `Write the reply in up to ${BODY_LIMIT} characters.` });
    }
    const ticket = await one("select id from tickets where id = $1 and account_id = $2", [
      req.params.id,
      req.user.account_id,
    ]);
    if (!ticket) return res.status(404).json({ error: "No such ticket." });
    const comment = await transaction(async (tx) => {
      const made = await tx.one(
        `insert into ticket_comments (ticket_id, author_id, body) values ($1, $2, $3)
         returning id, body, created_at`,
        [ticket.id, req.user.id, req.body.body.trim()],
      );
      await tx.query("update tickets set updated_at = now() where id = $1", [ticket.id]);
      return made;
    });
    res.status(201).json({ comment: { ...comment, author_name: req.user.name } });
  }),
);

router.post(
  "/:id/watchers",
  asyncRoute(async (req, res) => {
    const ticket = await one("select id from tickets where id = $1 and account_id = $2", [
      req.params.id,
      req.user.account_id,
    ]);
    if (!ticket) return res.status(404).json({ error: "No such ticket." });
    await query(
      "insert into ticket_watchers (ticket_id, user_id) values ($1, $2) on conflict do nothing",
      [ticket.id, req.user.id],
    );
    res.status(204).end();
  }),
);

router.delete(
  "/:id/watchers",
  asyncRoute(async (req, res) => {
    await query("delete from ticket_watchers where ticket_id = $1 and user_id = $2", [
      req.params.id,
      req.user.id,
    ]);
    res.status(204).end();
  }),
);

export default router;
