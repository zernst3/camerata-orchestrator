"use client";

import Link from "next/link";
import { useEffect, useState } from "react";
import { formatCents, formatDate } from "@/lib/format";

type OrderSummary = { id: string; status: string; total_cents: number; created_at: string };

export default function OrdersPage() {
  const [orders, setOrders] = useState<OrderSummary[] | null>(null);
  const [error, setError] = useState(false);

  useEffect(() => {
    fetch("/api/orders/list")
      .then((res) => {
        if (!res.ok) throw new Error(String(res.status));
        return res.json();
      })
      .then((data) => setOrders(data.orders))
      .catch(() => setError(true));
  }, []);

  if (error) {
    return <p className="error">Your orders could not be loaded.</p>;
  }
  if (!orders) {
    return <p>Loading your orders...</p>;
  }

  return (
    <section>
      <h1>Your orders</h1>
      <ul>
        {orders.map((order) => (
          <li key={order.id}>
            <Link href={`/account/orders/${order.id}`}>
              {formatDate(order.created_at)}, {formatCents(order.total_cents)}, {order.status}
            </Link>
          </li>
        ))}
      </ul>
    </section>
  );
}
