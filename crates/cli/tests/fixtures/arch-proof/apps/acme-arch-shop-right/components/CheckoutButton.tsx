"use client";

import { useRouter } from "next/navigation";
import { useRef, useState } from "react";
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
  const [pending, setPending] = useState(false);
  // One key per checkout: a repeated click or a retry places the same order. A declined card or
  // sold out items end that checkout, so the next press starts a new one with a new key.
  const idempotencyKey = useRef(crypto.randomUUID());

  async function placeOrder() {
    if (pending) return;
    setPending(true);
    setError(null);
    try {
      const res = await fetch("/api/checkout", {
        method: "POST",
        headers: { "Content-Type": "application/json", "Idempotency-Key": idempotencyKey.current },
        body: JSON.stringify({ items, paymentMethodId }),
      });
      const body = await res.json().catch(() => ({}));
      if (!res.ok) {
        if (res.status === 402 || res.status === 409) {
          idempotencyKey.current = crypto.randomUUID();
        }
        setError(body.error ?? "Checkout failed");
        return;
      }
      router.push(`/account/orders/${body.orderId}`);
    } catch {
      setError("We could not reach the shop. Please try again.");
    } finally {
      setPending(false);
    }
  }

  if (!paymentMethodId) {
    return <p>Add a card in your account to check out.</p>;
  }

  return (
    <div>
      <button type="button" onClick={placeOrder} disabled={pending}>
        {pending ? "Placing your order..." : "Place order"}
      </button>
      {error ? <p className="error">{error}</p> : null}
    </div>
  );
}
