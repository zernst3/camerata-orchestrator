// lib/supplier-bills.ts
const Bill = z.object({ orderNumber: z.string(), totalCents: z.number().int().positive() });

export async function bookBill(supplierId: string, scan: Uint8Array) {
  const { output: bill } = await generateText({
    model: openai("gpt-5.1"),
    output: Output.object({ schema: Bill }),
    messages: [{ role: "user", content: [{ type: "file", data: scan, mediaType: "application/pdf" }] }],
  });
  const order = await db.query.orders.findFirst({
    where: and(eq(orders.number, bill.orderNumber), eq(orders.supplierId, supplierId)),
  });
  if (!order || order.totalCents !== bill.totalCents) {
    await db.insert(billsToCheck).values({ supplierId, ...bill });
    return;
  }
  await db.insert(payouts).values({ orderId: order.id, amountCents: bill.totalCents });
}
