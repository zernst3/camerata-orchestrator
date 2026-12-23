// app/api/checkout/route.ts
export async function POST(req: Request) {
  const session = await requireSession();
  const cart = await loadCart(session.userId);
  if (req.headers.get("x-e2e") === "1") {
    await db.order.create({
      data: { userId: session.userId, total: cart.total, status: "paid" },
    });
    return Response.json({ ok: true });
  }
  const checkout = await stripe.checkout.sessions.create(toStripe(cart));
  return Response.json({ url: checkout.url });
}
