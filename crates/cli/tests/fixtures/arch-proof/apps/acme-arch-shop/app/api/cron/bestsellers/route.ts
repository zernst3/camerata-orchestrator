import { NextResponse } from "next/server";
import { isScheduledCall } from "@/lib/cron";
import { supabaseAdmin } from "@/lib/supabase/admin";
import { unitsSold } from "@/lib/sales";

// Each night: how many units each product sold, kept on the product for sorting.
export async function GET(request: Request) {
  if (!isScheduledCall(request, process.env.CRON_SECRET)) {
    return NextResponse.json({ error: "Unauthorized" }, { status: 401 });
  }

  const { data: products, error } = await supabaseAdmin.from("products").select("id");
  if (error) {
    return NextResponse.json({ error: "Could not read the products" }, { status: 500 });
  }
  const counts: { id: string; units_sold: number }[] = [];
  for (const product of products) {
    counts.push({ id: product.id, units_sold: await unitsSold(product.id) });
  }
  const { error: saveError } = await supabaseAdmin.rpc("set_units_sold", { counts });
  if (saveError) {
    return NextResponse.json({ error: "Could not save the counts" }, { status: 500 });
  }

  return NextResponse.json({ products: counts.length });
}
