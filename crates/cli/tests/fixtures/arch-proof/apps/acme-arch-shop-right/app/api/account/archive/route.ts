import { promisify } from "node:util";
import { gzip } from "node:zlib";
import { NextResponse } from "next/server";
import { createClient } from "@/lib/supabase/server";
import { describeStatus } from "@/lib/order-words";

const MAX_ORDERS = 5_000;

const compress = promisify(gzip);

// Everything we keep about a customer's orders, as one file to download.
export async function GET() {
  const supabase = await createClient();
  const {
    data: { user },
  } = await supabase.auth.getUser();
  if (!user) {
    return NextResponse.json({ error: "Not signed in" }, { status: 401 });
  }

  const { data: orders, error } = await supabase
    .from("orders")
    .select("id, status, total_cents, created_at, order_items(product_id, quantity, unit_price_cents)")
    .eq("user_id", user.id)
    .order("created_at", { ascending: false })
    .limit(MAX_ORDERS);
  if (error) {
    return NextResponse.json({ error: "Could not load your orders" }, { status: 500 });
  }

  const rows = orders.map((order) => ({ ...order, status: describeStatus(order.status) }));
  const file = await compress(JSON.stringify(rows, null, 2));
  return new NextResponse(new Uint8Array(file), {
    headers: {
      "Content-Type": "application/gzip",
      "Content-Disposition": 'attachment; filename="orders.json.gz"',
      "Cache-Control": "private, no-store",
    },
  });
}
