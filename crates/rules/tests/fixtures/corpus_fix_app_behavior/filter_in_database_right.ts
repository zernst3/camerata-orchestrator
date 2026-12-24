// app/api/orders/[id]/route.ts
export async function orderSummary(orderId: string) {
  const { teamId } = await requireSession();
  const lines = await prisma.orderLine.findMany({ where: { orderId, order: { teamId } } });
  const totalCents = lines.reduce((sum, l) => sum + l.priceCents * l.quantity, 0);
  return { lines, totalCents };
}
