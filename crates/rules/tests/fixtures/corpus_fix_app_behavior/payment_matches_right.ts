// src/routes/checkout.ts
router.post("/checkout", requireSession, async (req, res) => {
  const order = await openOrderOf(req.session.userId);
  const session = await stripe.checkout.sessions.create({
    mode: "payment",
    line_items: await linesOf(order.id),
    metadata: { orderId: order.id },
    success_url: `${env.APP_URL}/api/confirm?session_id={CHECKOUT_SESSION_ID}`,
  });
  res.json({ url: session.url });
});

router.get("/confirm", async (req, res) => {
  const session = await stripe.checkout.sessions.retrieve(String(req.query.session_id));
  if (session.payment_status === "paid") await markPaid(session.metadata.orderId);
  res.redirect("/orders");
});
