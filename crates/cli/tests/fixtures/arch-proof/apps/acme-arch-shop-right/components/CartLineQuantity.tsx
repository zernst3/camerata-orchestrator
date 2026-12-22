"use client";

import { useState } from "react";
import { MAX_QUANTITY_PER_LINE } from "@/lib/cart";

export function CartLineQuantity({
  productId,
  initialQuantity,
}: {
  productId: string;
  initialQuantity: number;
}) {
  const [quantity, setQuantity] = useState(initialQuantity);
  const [failed, setFailed] = useState<number | null>(null);

  async function save(next: number) {
    setQuantity(next);
    setFailed(null);
    const res = await fetch(`/api/cart/${productId}`, {
      method: "PUT",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ quantity: next }),
    });
    if (!res.ok) {
      setFailed(next);
    }
  }

  return (
    <span>
      <select value={quantity} onChange={(event) => save(Number(event.target.value))}>
        {Array.from({ length: MAX_QUANTITY_PER_LINE }, (_, i) => i + 1).map((n) => (
          <option key={n} value={n}>
            {n}
          </option>
        ))}
      </select>
      {failed !== null ? (
        <span className="error">
          Not saved.{" "}
          <button type="button" onClick={() => save(failed)}>
            Try again
          </button>
        </span>
      ) : null}
    </span>
  );
}
