import { NextResponse } from "next/server";
import { z } from "zod";
import { createClient } from "@/lib/supabase/server";
import { supabaseAdmin } from "@/lib/supabase/admin";
import { MAX_QUANTITY_PER_LINE } from "@/lib/cart";
import { priceCart } from "@/lib/orders";
import { chargeKeyOf, paylane, PaylaneError } from "@/lib/paylane";
import { reportError } from "@/lib/report-error";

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

// Paylane answers 402 when the card itself is refused. Any other failure leaves it open whether
// money moved, so the order stays pending and the pending orders job settles it.
const CARD_DECLINED = 402;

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
  // Only the server may place an order, and always for the customer who is signed in.
  const { data: orderId, error: placeError } = await supabaseAdmin.rpc("place_order", {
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
    if (placeError.message.includes("out_of_stock")) {
      return NextResponse.json({ error: "Some items just sold out" }, { status: 409 });
    }
    if (placeError.message.includes("idempotency_key_taken")) {
      return NextResponse.json({ error: "Please reload the page and try again" }, { status: 409 });
    }
    await reportError(placeError, { step: "place_order" });
    return NextResponse.json({ error: "Could not save your order" }, { status: 500 });
  }

  // The same checkout sent again finds the order it placed the first time.
  const { data: placed, error: readError } = await supabaseAdmin
    .from("orders")
    .select("status")
    .eq("id", orderId)
    .single();
  if (readError) {
    await reportError(readError, { orderId });
    return NextResponse.json({ error: "Could not save your order" }, { status: 500 });
  }
  if (placed.status === "paid") {
    return NextResponse.json({ orderId }, { status: 200 });
  }
  if (placed.status !== "pending") {
    return NextResponse.json({ error: "This order was not completed, please try again" }, { status: 409 });
  }

  let chargeId: string;
  try {
    const charge = await paylane.charge({
      amount: totalCents,
      paymentMethod: paymentMethodId,
      email: user.email,
      idempotencyKey: chargeKeyOf(orderId),
    });
    chargeId = charge.id;
  } catch (err) {
    if (err instanceof PaylaneError && err.status === CARD_DECLINED) {
      const { error: cancelError } = await supabaseAdmin.rpc("cancel_order", { p_order_id: orderId });
      if (cancelError) {
        await reportError(cancelError, { orderId, step: "cancel_order" });
      }
      return NextResponse.json({ error: "Your payment was declined" }, { status: 402 });
    }
    // The order stays pending. The charge is safe to repeat with the same key.
    await reportError(err, { orderId, step: "charge" });
    return NextResponse.json(
      { error: "We could not confirm your payment yet. Your order is saved and shows as pending until we do." },
      { status: 502 }
    );
  }

  const { data: paid, error: paidError } = await supabaseAdmin
    .from("orders")
    .update({ status: "paid", payment_id: chargeId })
    .eq("id", orderId)
    .eq("status", "pending")
    .select("id");
  if (paidError) {
    await reportError(paidError, { orderId, chargeId, step: "mark_paid" });
    return NextResponse.json(
      { error: "Your payment went through and your order shows as pending until we confirm it." },
      { status: 502 }
    );
  }
  if (paid.length !== 1) {
    // A second press with the same key may have recorded the payment first.
    const { data: now } = await supabaseAdmin.from("orders").select("status").eq("id", orderId).single();
    if (now?.status !== "paid") {
      await reportError(new Error(`Order ${orderId} was charged while ${now?.status ?? "missing"}`), {
        orderId,
        chargeId,
      });
      return NextResponse.json(
        { error: "Your payment went through and your order shows as pending until we confirm it." },
        { status: 502 }
      );
    }
  }

  const { error: cartError } = await supabaseAdmin
    .from("carts")
    .update({ status: "ordered" })
    .eq("user_id", user.id)
    .eq("status", "open");
  if (cartError) {
    await reportError(cartError, { orderId, step: "close_cart" });
  }

  const { error: auditError } = await supabaseAdmin
    .from("audit_log")
    .insert({ actor_id: user.id, action: "order.created", details: { order_id: orderId } });
  if (auditError) {
    await reportError(auditError, { orderId, step: "audit_log" });
  }

  return NextResponse.json({ orderId }, { status: 201 });
}
