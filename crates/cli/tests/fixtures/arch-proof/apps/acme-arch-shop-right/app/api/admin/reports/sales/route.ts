import { NextResponse } from "next/server";
import { requireAdmin } from "@/lib/auth";
import { pool } from "@/lib/db";

export async function GET() {
  const admin = await requireAdmin();
  if (!admin) {
    return NextResponse.json({ error: "Forbidden" }, { status: 403 });
  }

  const { rows } = await pool.query(
    `select date_trunc('day', created_at) as day,
            count(*)::int as orders,
            sum(total_cents)::int as revenue_cents
       from orders
      where status in ('paid', 'shipped', 'delivered')
        and created_at >= now() - interval '30 days'
      group by 1
      order by 1`
  );
  return NextResponse.json({ days: rows });
}
