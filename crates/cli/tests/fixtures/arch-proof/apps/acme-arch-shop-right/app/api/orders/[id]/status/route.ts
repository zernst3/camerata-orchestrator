import { NextResponse } from "next/server";
import { z } from "zod";
import { recordOfficeAction } from "@/lib/audit";
import { requireAdmin } from "@/lib/auth";
import { supabaseAdmin } from "@/lib/supabase/admin";
import { NEXT_STATUSES, ORDER_STATUSES, type OrderStatus } from "@/lib/orders";

const StatusSchema = z.object({
  status: z.enum(ORDER_STATUSES as [OrderStatus, ...OrderStatus[]]),
});

export async function PATCH(request: Request, { params }: { params: Promise<{ id: string }> }) {
  const admin = await requireAdmin();
  if (!admin) {
    return NextResponse.json({ error: "Forbidden" }, { status: 403 });
  }
  const { id } = await params;

  const parsed = StatusSchema.safeParse(await request.json());
  if (!parsed.success) {
    return NextResponse.json({ error: "Unknown status" }, { status: 400 });
  }
  const next = parsed.data.status;

  if (next === "cancelled") {
    // Cancelling gives the stock back in the same step as the status.
    const { data: cancelled, error: cancelError } = await supabaseAdmin.rpc("cancel_order", { p_order_id: id });
    if (cancelError) {
      return NextResponse.json({ error: "Could not cancel the order" }, { status: 500 });
    }
    if (!cancelled) {
      return NextResponse.json({ error: "Only a pending order can be cancelled; refund a paid one" }, { status: 409 });
    }
    await recordOfficeAction(admin.id, "order.status", { order_id: id, status: "cancelled" });
    return NextResponse.json({ id, status: "cancelled" });
  }

  // Only move the order from a status that allows this step.
  const allowedFrom = ORDER_STATUSES.filter((from) => NEXT_STATUSES[from].includes(next));
  const { data, error } = await supabaseAdmin
    .from("orders")
    .update({ status: next, ...(next === "delivered" ? { delivered_at: new Date().toISOString() } : {}) })
    .eq("id", id)
    .in("status", allowedFrom)
    .select("id, status")
    .maybeSingle();
  if (error) {
    return NextResponse.json({ error: "Could not update the order" }, { status: 500 });
  }
  if (!data) {
    return NextResponse.json({ error: `The order cannot move to ${next} from where it is` }, { status: 409 });
  }

  await recordOfficeAction(admin.id, "order.status", { order_id: data.id, status: data.status });
  return NextResponse.json(data);
}
