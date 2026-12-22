import { NextResponse } from "next/server";
import { z } from "zod";
import { createClient } from "@/lib/supabase/server";
import { MAX_QUANTITY_PER_LINE } from "@/lib/cart";
import { priceCart } from "@/lib/orders";
import { paylane, PaylaneError } from "@/lib/paylane";

const CheckoutSchema = z.object({
  items: z
    .array(
      z.object({
        productId: z.string().uuid(),
        quantity: z.number().int().min(1).max(MAX_QUANTITY_PER_LINE),
      })
    )
    .min(1),
  paymentMethodId: z.string().min(1),
});

export async function POST(request: Request) {
  const supabase = await createClient();
  const {
    data: { user },
  } = await supabase.auth.getUser();
  if (!user) {
    return NextResponse.json({ error: "Please sign in to check out" }, { status: 401 });
  }

  const idempotencyKey = request.headers.get("Idempotency-Key");
  if (!idempotencyKey) {
    return NextResponse.json({ error: "Missing Idempotency-Key" }, { status: 400 });
  }

  const parsed = CheckoutSchema.safeParse(await request.json());
  if (!parsed.success) {
    return NextResponse.json({ error: "Your cart could not be read" }, { status: 400 });
  }
  const { items, paymentMethodId } = parsed.data;

  const { lines, totalCents } = await priceCart(supabase, user.id, items);

  // The order, its items and the stock are saved together, as pending, before any money moves.
  const { data: orderId, error: placeError } = await supabase.rpc("place_order", {
    p_user_id: user.id,
    p_items: lines.map((line) => ({
      product_id: line.productId,
      quantity: line.quantity,
      unit_price_cents: line.unitPriceCents,
    })),
    p_total_cents: totalCents,
    p_idempotency_key: idempotencyKey,
  });
  if (placeError) {
    const outOfStock = placeError.message.includes("out_of_stock");
    return NextResponse.json(
      { error: outOfStock ? "Some items just sold out" : "Could not save your order" },
      { status: outOfStock ? 409 : 500 }
    );
  }

  const { data: existing } = await supabase
    .from("orders")
    .select("status")
    .eq("id", orderId)
    .single();
  if (existing?.status !== "pending") {
    return NextResponse.json({ orderId }, { status: 200 });
  }

  let chargeId: string;
  try {
    const charge = await paylane.charge({
      amount: totalCents,
      paymentMethod: paymentMethodId,
      email: user.email,
      idempotencyKey: `order-${orderId}`,
    });
    chargeId = charge.id;
  } catch (err) {
    if (err instanceof PaylaneError && err.status < 500) {
      await supabase.rpc("cancel_order", { p_order_id: orderId });
      return NextResponse.json({ error: "Your payment was declined" }, { status: 402 });
    }
    // The order stays pending; the charge is safe to repeat with the same key.
    throw err;
  }

  await supabase
    .from("orders")
    .update({ status: "paid", payment_id: chargeId })
    .eq("id", orderId)
    .eq("status", "pending");

  await supabase
    .from("audit_log")
    .insert({ actor_id: user.id, action: "order.created", details: { order_id: orderId } });

  return NextResponse.json({ orderId }, { status: 201 });
}
