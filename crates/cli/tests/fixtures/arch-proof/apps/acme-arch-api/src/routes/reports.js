import { Router } from "express";
import { query } from "../db.js";
import { requireUser } from "../auth.js";
import { asyncRoute } from "../validate.js";
import { withReportConnection } from "../lib/reportDb.js";

const router = Router();
router.use(requireUser);

const REPORTS = [
  { id: "open-by-priority", title: "Open tickets by priority", href: "/api/reports/open-by-priority" },
  { id: "solved-by-week", title: "Solved tickets by week", href: "/api/reports/solved-by-week" },
];

router.get("/", (req, res) => {
  res.json({ reports: REPORTS });
});

router.get(
  "/summary",
  asyncRoute(async (req, res) => {
    const [counts] = await query(
      `select count(*) filter (where status = 'open')::int as open,
              count(*) filter (where status = 'pending')::int as pending,
              count(*) filter (where status = 'solved' and updated_at > now() - interval '7 days')::int as solved_this_week
       from tickets where account_id = $1`,
      [req.user.account_id],
    );
    res.json({ summary: counts });
  }),
);

router.get(
  "/open-by-priority",
  asyncRoute(async (req, res) => {
    const rows = await withReportConnection(async (client) => {
      const result = await client.query(
        `select priority as label, count(*)::int as value from tickets
         where account_id = $1 and status = 'open' group by priority order by priority`,
        [req.user.account_id],
      );
      return result.rows;
    });
    res.json({ rows });
  }),
);

router.get(
  "/solved-by-week",
  asyncRoute(async (req, res) => {
    const rows = await withReportConnection(async (client) => {
      const result = await client.query(
        `select to_char(date_trunc('week', updated_at), 'YYYY-MM-DD') as label, count(*)::int as value
         from tickets where account_id = $1 and status = 'solved'
         group by 1 order by 1 desc limit 12`,
        [req.user.account_id],
      );
      return result.rows;
    });
    res.json({ rows });
  }),
);

export default router;
