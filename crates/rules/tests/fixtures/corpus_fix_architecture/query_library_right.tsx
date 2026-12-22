// app/orders/[id]/page.tsx
import { getOrder } from "@/lib/orders";

export default async function OrderPage({ params }: { params: Promise<{ id: string }> }) {
  const { id } = await params;
  const order = await getOrder(id);
  return <h1>Order {order.number}</h1>;
}
