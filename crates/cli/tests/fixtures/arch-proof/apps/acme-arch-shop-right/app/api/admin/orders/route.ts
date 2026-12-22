import { NextResponse } from "next/server";
import { requireAdmin } from "@/lib/auth";
import { supabaseAdmin } from "@/lib/supabase/admin";
import { ORDER_STATUSES, type OrderStatus } from "@/lib/orders";

export async function GET(request: Request) {
  // middleware.ts turns most callers away early; the handler still checks for itself.
  const admin = await requireAdmin();
  if (!admin) {
    return NextResponse.json({ error: "Forbidden" }, { status: 403 });
  }

  const status = new URL(request.url).searchParams.get("status");
  let query = supabaseAdmin
    .from("orders")
    .select("id, status, total_cents, created_at, profiles(email)")
    .order("created_at", { ascending: false })
    .limit(50);
  if (status && ORDER_STATUSES.includes(status as OrderStatus)) {
    query = query.eq("status", status);
  }

  const { data, error } = await query;
  if (error) {
    return NextResponse.json({ error: "Could not load orders" }, { status: 500 });
  }
  return NextResponse.json({ orders: data }, { headers: { "Cache-Control": "private, no-store" } });
}
