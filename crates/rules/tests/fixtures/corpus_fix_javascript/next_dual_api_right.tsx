"use client";

import useSWR from "swr";
import { apiGet } from "@/lib/client-api";

type Order = { id: string; total: number };

export function Orders() {
  const { data } = useSWR("/api/orders", apiGet<Order[]>);
  return (
    <ul>
      {(data ?? []).map((order) => (
        <li key={order.id}>{order.total}</li>
      ))}
    </ul>
  );
}
