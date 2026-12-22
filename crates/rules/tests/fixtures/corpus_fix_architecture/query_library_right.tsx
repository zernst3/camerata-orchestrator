import { getOrder } from "@/lib/orders";

// A React Server Component: the data is read on the server.
export default async function OrderPage({ params }: { params: Promise<{ id: string }> }) {
  const { id } = await params;
  const order = await getOrder(id);
  return <h1>Order {order.number}</h1>;
}
