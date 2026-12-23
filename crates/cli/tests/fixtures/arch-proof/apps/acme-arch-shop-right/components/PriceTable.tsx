"use client";

import { useState } from "react";
import type { ProductSummary } from "@/lib/catalog";
import { formatCents } from "@/lib/format";

// The products come newest first.
export function PriceTable({ products }: { products: ProductSummary[] }) {
  const [byPrice, setByPrice] = useState(false);
  const rows = byPrice ? [...products].sort((a, b) => a.price_cents - b.price_cents) : products;

  return (
    <>
      <p>New in the shop: {products[0]?.name}</p>
      <button type="button" onClick={() => setByPrice(!byPrice)}>
        {byPrice ? "Newest first" : "Cheapest first"}
      </button>
      <ul>
        {rows.map((product) => (
          <li key={product.id}>
            {product.name}: {formatCents(product.price_cents)}
          </li>
        ))}
      </ul>
    </>
  );
}
