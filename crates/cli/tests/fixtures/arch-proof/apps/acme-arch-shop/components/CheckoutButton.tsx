"use client";

import { useRouter } from "next/navigation";
import { useState } from "react";
import type { CartItem } from "@/lib/cart";

export function CheckoutButton({
  items,
  paymentMethodId,
}: {
  items: CartItem[];
  paymentMethodId: string | null;
}) {
  const router = useRouter();
  const [error, setError] = useState<string | null>(null);

  async function placeOrder() {
    setError(null);
    const res = await fetch("/api/checkout", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ items, paymentMethodId }),
    });
    const body = await res.json();
    if (!res.ok) {
      setError(body.error ?? "Checkout failed");
      return;
    }
    router.push(`/account/orders/${body.orderId}`);
  }

  if (!paymentMethodId) {
    return <p>Add a card in your account to check out.</p>;
  }

  return (
    <div>
      <button type="button" onClick={placeOrder}>
        Place order
      </button>
      {error ? <p className="error">{error}</p> : null}
    </div>
  );
}
