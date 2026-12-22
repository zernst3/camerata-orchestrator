"use client";

import { useEffect, useState } from "react";

export default function OrderPage({ id }: { id: string }) {
  const [order, setOrder] = useState<{ number: string } | null>(null);

  useEffect(() => {
    fetch(`/api/orders/${id}`)
      .then((response) => response.json())
      .then(setOrder);
  }, [id]);

  return <h1>Order {order?.number ?? "..."}</h1>;
}
