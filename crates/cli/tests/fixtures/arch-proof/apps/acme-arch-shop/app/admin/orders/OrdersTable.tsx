"use client";

import { useEffect, useState } from "react";
import { ORDER_STATUSES } from "@/lib/orders";
import { formatCents, formatDate } from "@/lib/format";

type AdminOrder = { id: string; status: string; total_cents: number; created_at: string };

export function OrdersTable() {
  const [status, setStatus] = useState<string>("");
  const [orders, setOrders] = useState<AdminOrder[]>([]);

  useEffect(() => {
    const controller = new AbortController();
    const query = status ? `?status=${status}` : "";
    fetch(`/api/admin/orders${query}`, { signal: controller.signal })
      .then((res) => {
        if (!res.ok) throw new Error(`Orders answered ${res.status}`);
        return res.json();
      })
      .then((data) => setOrders(data.orders ?? []))
      .catch((err) => {
        if (err.name !== "AbortError") console.error(err);
      });
    return () => controller.abort();
  }, [status]);

  return (
    <div>
      <select value={status} onChange={(event) => setStatus(event.target.value)}>
        <option value="">All</option>
        {ORDER_STATUSES.map((s) => (
          <option key={s} value={s}>
            {s}
          </option>
        ))}
      </select>
      <table>
        <tbody>
          {orders.map((order) => (
            <tr key={order.id}>
              <td>{formatDate(order.created_at)}</td>
              <td>{formatCents(order.total_cents)}</td>
              <td>{order.status}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}
