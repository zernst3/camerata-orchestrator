import { NextResponse } from "next/server";
import { z } from "zod";
import { getUser } from "@/lib/auth";
import { supabaseAdmin } from "@/lib/supabase/admin";
import { paylane, PaylaneError } from "@/lib/paylane";
import { reportError } from "@/lib/report-error";

const ConfirmSchema = z.object({ paymentId: z.string().regex(/^pay_[A-Za-z0-9]+$/) });

// The customer pays a pending order on Paylane's own page and comes back with the payment's id.
export async function POST(request: Request, { params }: { params: Promise<{ id: string }> }) {
  const user = await getUser();
  if (!user) {
    return NextResponse.json({ error: "Not signed in" }, { status: 401 });
  }
  const { id } = await params;

  const parsed = ConfirmSchema.safeParse(await request.json());
  if (!parsed.success) {
    return NextResponse.json({ error: "The payment could not be read" }, { status: 400 });
  }

  const { data: order, error: orderError } = await supabaseAdmin
    .from("orders")
    .select("id, total_cents")
    .eq("id", id)
    .eq("user_id", user.id)
    .eq("status", "pending")
    .maybeSingle();
  if (orderError) {
    return NextResponse.json({ error: "Could not load the order" }, { status: 500 });
  }
  if (!order) {
    return NextResponse.json({ error: "There is no open order with this number" }, { status: 404 });
  }

  let payment: Awaited<ReturnType<typeof paylane.getPayment>>;
  try {
    payment = await paylane.getPayment(parsed.data.paymentId);
  } catch (err) {
    if (!(err instanceof PaylaneError)) throw err;
    await reportError(err, { orderId: id, step: "get_payment" });
    return NextResponse.json({ error: "We could not find this payment" }, { status: 502 });
  }
  if (payment.reference !== order.id || payment.amount !== order.total_cents || payment.currency !== "usd") {
    return NextResponse.json({ error: "This payment belongs to another order" }, { status: 409 });
  }
  if (payment.status !== "succeeded") {
    return NextResponse.json({ error: "This payment is not finished yet" }, { status: 409 });
  }

  const { data: paid, error } = await supabaseAdmin
    .from("orders")
    .update({ status: "paid", payment_id: payment.id })
    .eq("id", order.id)
    .eq("status", "pending")
    .select("id");
  if (error) {
    await reportError(error, { orderId: id, step: "mark_paid" });
    return NextResponse.json({ error: "Could not confirm the order" }, { status: 500 });
  }
  if (paid.length === 0) {
    return NextResponse.json({ error: "This order was changed in the meantime" }, { status: 409 });
  }
  return NextResponse.json({ orderId: order.id });
}
