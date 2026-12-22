import { NextResponse } from "next/server";
import { z } from "zod";
import { createClient } from "@/lib/supabase/server";
import { supabaseAdmin } from "@/lib/supabase/admin";
import { MAX_QUANTITY_PER_LINE } from "@/lib/cart";
import { priceCart } from "@/lib/orders";
import { OutOfStockError, releaseStock, reserveStock } from "@/lib/inventory";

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

  const parsed = CheckoutSchema.safeParse(await request.json());
  if (!parsed.success) {
    return NextResponse.json({ error: "Your cart could not be read" }, { status: 400 });
  }
  const { items, paymentMethodId } = parsed.data;

  const { lines, totalCents } = await priceCart(supabase, user.id, items);

  const reserved: typeof lines = [];
  try {
    for (const line of lines) {
      await reserveStock(supabaseAdmin, line.productId, line.quantity);
      reserved.push(line);
    }
  } catch (err) {
    // Give back what was taken before the line that failed.
    await Promise.all(reserved.map((line) => releaseStock(supabaseAdmin, line.productId, line.quantity)));
    if (err instanceof OutOfStockError) {
      return NextResponse.json({ error: err.message }, { status: 409 });
    }
    throw err;
  }

  // Charge the customer's card.
  const chargeRes = await fetch("https://api.paylane.example/v1/charges", {
    method: "POST",
    headers: {
      "Content-Type": "application/json",
      Authorization: `Bearer ${process.env.PAYLANE_SECRET_KEY!}`,
    },
    body: JSON.stringify({
      amount: totalCents,
      currency: "usd",
      payment_method: paymentMethodId,
      customer_email: user.email,
      receipt_email: user.email,
    }),
  });

  if (!chargeRes.ok) {
    // Nothing was bought, so the reserved stock goes back.
    await Promise.all(lines.map((line) => releaseStock(supabaseAdmin, line.productId, line.quantity)));
    return NextResponse.json({ error: "Your payment was declined" }, { status: 402 });
  }
  const charge = await chargeRes.json();

  // Save the order and its items.
  const { data: order, error: orderError } = await supabaseAdmin
    .from("orders")
    .insert({ user_id: user.id, status: "paid", total_cents: totalCents, payment_id: charge.id })
    .select("id")
    .single();
  if (orderError) {
    return NextResponse.json({ error: "Could not save your order" }, { status: 500 });
  }

  const { error: itemsError } = await supabaseAdmin.from("order_items").insert(
    lines.map((line) => ({
      order_id: order.id,
      product_id: line.productId,
      quantity: line.quantity,
      unit_price_cents: line.unitPriceCents,
    }))
  );
  if (itemsError) {
    return NextResponse.json({ error: "Could not save your order" }, { status: 500 });
  }

  const { error: cartError } = await supabaseAdmin
    .from("carts")
    .update({ status: "ordered" })
    .eq("user_id", user.id)
    .eq("status", "open");
  if (cartError) {
    console.error("Could not close the cart", order.id, cartError);
  }

  const { error: auditError } = await supabaseAdmin
    .from("audit_log")
    .insert({ actor_id: user.id, action: "order.created", details: { order_id: order.id } });
  if (auditError) {
    console.error("Could not write the audit log", order.id, auditError);
  }

  return NextResponse.json({ orderId: order.id }, { status: 201 });
}
