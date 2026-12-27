import { NextResponse } from "next/server";
import { recordOfficeAction } from "@/lib/audit";
import { requireAdmin } from "@/lib/auth";
import { supabaseAdmin } from "@/lib/supabase/admin";

export async function POST(_request: Request, { params }: { params: Promise<{ id: string }> }) {
  const admin = await requireAdmin();
  if (!admin) {
    return NextResponse.json({ error: "Forbidden" }, { status: 403 });
  }
  const { id } = await params;

  // Mark the order first so a refund is never lost if the request below fails part way.
  const { data: order, error } = await supabaseAdmin
    .from("orders")
    .update({ status: "refund_requested" })
    .eq("id", id)
    // refund_requested is here so a refund that failed part way can be sent again; the key below
    // makes Paylane refund once however often it is sent.
    .in("status", ["paid", "shipped", "delivered", "refund_requested"])
    .select("id, payment_id, total_cents")
    .maybeSingle();
  if (error) {
    return NextResponse.json({ error: "Could not update the order" }, { status: 500 });
  }
  if (!order) {
    return NextResponse.json({ error: "This order cannot be refunded" }, { status: 409 });
  }

  // Written before the money moves, so no refund goes out without a name to it.
  await recordOfficeAction(admin.id, "order.refund", { order_id: order.id, amount_cents: order.total_cents });

  const res = await fetch("https://api.paylane.example/v1/refunds", {
    method: "POST",
    headers: {
      "Content-Type": "application/json",
      Authorization: `Bearer ${process.env.PAYLANE_SECRET_KEY!}`,
      "Idempotency-Key": `refund-${order.id}`,
    },
    body: JSON.stringify({ charge: order.payment_id, amount: order.total_cents }),
  });
  if (!res.ok) {
    const body = await res.text();
    console.error("Paylane refund failed", res.status, body);
    return NextResponse.json({ error: "The refund did not go through" }, { status: 502 });
  }

  const { error: refundedError } = await supabaseAdmin
    .from("orders")
    .update({ status: "refunded" })
    .eq("id", order.id)
    .eq("status", "refund_requested");
  if (refundedError) {
    // The money went back; sending the refund again marks the order.
    console.error("Refund sent but the order was not marked", order.id, refundedError);
    return NextResponse.json({ error: "The refund went through but the order was not updated" }, { status: 500 });
  }

  return NextResponse.json({ refunded: true });
}
