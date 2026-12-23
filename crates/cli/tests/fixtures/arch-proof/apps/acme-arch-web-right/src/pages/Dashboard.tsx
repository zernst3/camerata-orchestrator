import { useEffect, useState } from "react";
import { Link } from "react-router-dom";
import { apiFetch } from "../api/client";
import { ticketStats } from "../api/tickets";
import type { TicketStatus } from "../types";

type Summary = { open: number; pending: number; solved_this_week: number };

export function Dashboard() {
  const [summary, setSummary] = useState<Summary | null>(null);
  const [counts, setCounts] = useState<Record<TicketStatus, number> | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let current = true;
    Promise.all([apiFetch<{ summary: Summary }>("/api/reports/summary"), ticketStats()])
      .then(([data, stats]) => {
        if (!current) return;
        setSummary(data.summary);
        setCounts(stats);
      })
      .catch((e: Error) => current && setError(e.message));
    return () => {
      current = false;
    };
  }, []);

  if (error) return <p className="error">{error}</p>;
  if (!summary || !counts) return <p>Loading</p>;
  return (
    <section>
      <h1>Today</h1>
      <ul>
        <li>{summary.open} open tickets</li>
        <li>{summary.pending} waiting on a customer</li>
        <li>{summary.solved_this_week} solved this week</li>
        <li>{counts.closed} closed in all</li>
      </ul>
      <Link to="/tickets/new">New ticket</Link>
    </section>
  );
}
