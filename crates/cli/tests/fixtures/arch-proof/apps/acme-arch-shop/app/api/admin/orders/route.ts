import { NextResponse } from "next/server";
import { supabaseAdmin } from "@/lib/supabase/admin";
import { ORDER_STATUSES, type OrderStatus } from "@/lib/orders";

// Only admins reach this handler: middleware.ts checks the role for every /api/admin route.
export async function GET(request: Request) {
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
