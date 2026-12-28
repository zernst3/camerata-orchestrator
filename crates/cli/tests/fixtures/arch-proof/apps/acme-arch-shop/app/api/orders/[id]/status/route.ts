import { NextResponse } from "next/server";
import { z } from "zod";
import { recordOfficeAction } from "@/lib/audit";
import { requireAdmin } from "@/lib/auth";
import { supabaseAdmin } from "@/lib/supabase/admin";
import { ORDER_STATUSES } from "@/lib/orders";

const StatusSchema = z.object({
  status: z.enum(ORDER_STATUSES as [string, ...string[]]),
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

  const { data, error } = await supabaseAdmin
    .from("orders")
    .update({
      status: parsed.data.status,
      ...(parsed.data.status === "delivered" ? { delivered_at: new Date().toISOString() } : {}),
    })
    .eq("id", id)
    .select("id, status")
    .single();
  if (error) {
    return NextResponse.json({ error: "Could not update the order" }, { status: 500 });
  }

  await recordOfficeAction(admin.id, "order.status", { order_id: data.id, status: data.status });
  return NextResponse.json(data);
}
