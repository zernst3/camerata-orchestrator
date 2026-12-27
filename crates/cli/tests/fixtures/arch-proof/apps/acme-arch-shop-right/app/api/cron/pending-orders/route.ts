import { NextResponse } from "next/server";
import { isScheduledCall } from "@/lib/cron";
import { env } from "@/lib/env";
import { supabaseAdmin } from "@/lib/supabase/admin";
import { chargeKeyOf, paylane } from "@/lib/paylane";
import { reportError } from "@/lib/report-error";

// An order stays pending when the answer of the payment was lost. After this long the checkout
// is over, so the job asks Paylane what happened and records it.
const SETTLE_AFTER_MS = 30 * 60 * 1000;

export async function GET(request: Request) {
  if (!isScheduledCall(request, env.CRON_SECRET)) {
    return NextResponse.json({ error: "Unauthorized" }, { status: 401 });
  }

  const cutoff = new Date(Date.now() - SETTLE_AFTER_MS).toISOString();
  const { data: orders, error } = await supabaseAdmin
    .from("orders")
    .select("id")
    .eq("status", "pending")
    .lt("created_at", cutoff)
    .order("created_at")
    .limit(50);
  if (error) {
    return NextResponse.json({ error: "Could not load orders" }, { status: 500 });
  }

  // Each step only moves an order that is still pending, so a second run, or two at once,
  // changes nothing twice.
  const results = await Promise.allSettled(orders.map((order) => settle(order.id)));
  for (const result of results) {
    if (result.status === "rejected") {
      await reportError(result.reason, { job: "pending-orders" });
    }
  }

  return NextResponse.json({ checked: orders.length });
}

async function settle(orderId: string) {
  const charge = await paylane.findCharge(chargeKeyOf(orderId));
  if (charge?.status === "succeeded") {
    const { error } = await supabaseAdmin
      .from("orders")
      .update({ status: "paid", payment_id: charge.id })
      .eq("id", orderId)
      .eq("status", "pending");
    if (error) throw error;
    return;
  }
  if (charge === null || charge.status === "failed") {
    const { error } = await supabaseAdmin.rpc("cancel_order", { p_order_id: orderId });
    if (error) throw error;
  }
  // A charge Paylane is still working on is looked at again on the next run.
}
