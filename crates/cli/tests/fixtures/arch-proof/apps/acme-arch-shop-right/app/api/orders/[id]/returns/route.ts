import { NextResponse } from "next/server";
import { z } from "zod";
import { createClient } from "@/lib/supabase/server";
import { isReturnable } from "@/lib/returns";

const ReturnSchema = z.object({
  reason: z.string().trim().min(3).max(500),
});

export async function POST(request: Request, { params }: { params: Promise<{ id: string }> }) {
  const supabase = await createClient();
  const {
    data: { user },
  } = await supabase.auth.getUser();
  if (!user) {
    return NextResponse.json({ error: "Not signed in" }, { status: 401 });
  }
  const { id } = await params;

  const parsed = ReturnSchema.safeParse(await request.json());
  if (!parsed.success) {
    return NextResponse.json({ error: "Please tell us why you are returning it" }, { status: 400 });
  }

  const { data: order } = await supabase
    .from("orders")
    .select("id, status, delivered_at")
    .eq("id", id)
    .eq("user_id", user.id)
    .maybeSingle();
  if (!order) {
    return NextResponse.json({ error: "Order not found" }, { status: 404 });
  }
  if (!isReturnable(order)) {
    return NextResponse.json({ error: "This order can no longer be returned" }, { status: 409 });
  }

  const { error } = await supabase
    .from("return_requests")
    .insert({ order_id: order.id, user_id: user.id, reason: parsed.data.reason });
  if (error) {
    return NextResponse.json({ error: "Could not request the return" }, { status: 500 });
  }

  return NextResponse.json({ requested: true }, { status: 201 });
}
