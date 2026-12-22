"use client";

import useSWR from "swr";

type Order = { id: string; total: number };

export function Orders() {
  const { data } = useSWR("/api/orders", (url: string) =>
    fetch(url, { credentials: "include" }).then((r) => r.json() as Promise<Order[]>));
  return (
    <ul>
      {(data ?? []).map((order) => (
        <li key={order.id}>{order.total}</li>
      ))}
    </ul>
  );
}
