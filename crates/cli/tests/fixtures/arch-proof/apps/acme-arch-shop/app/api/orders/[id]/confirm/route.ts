import { NextResponse } from "next/server";
import { z } from "zod";
import { getUser } from "@/lib/auth";
import { supabaseAdmin } from "@/lib/supabase/admin";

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

  const res = await fetch(`https://api.paylane.example/v1/payments/${parsed.data.paymentId}`, {
    headers: { Authorization: `Bearer ${process.env.PAYLANE_SECRET_KEY!}`, Accept: "application/json" },
    signal: AbortSignal.timeout(15_000),
  });
  if (!res.ok) {
    return NextResponse.json({ error: "We could not find this payment" }, { status: 502 });
  }
  const payment = (await res.json()) as { id: string; status: string };
  if (payment.status !== "succeeded") {
    return NextResponse.json({ error: "This payment is not finished yet" }, { status: 409 });
  }

  const { data: paid, error } = await supabaseAdmin
    .from("orders")
    .update({ status: "paid", payment_id: payment.id })
    .eq("id", id)
    .eq("user_id", user.id)
    .eq("status", "pending")
    .select("id");
  if (error) {
    return NextResponse.json({ error: "Could not confirm the order" }, { status: 500 });
  }
  if (paid.length === 0) {
    return NextResponse.json({ error: "There is no open order with this number" }, { status: 404 });
  }
  return NextResponse.json({ orderId: id });
}
