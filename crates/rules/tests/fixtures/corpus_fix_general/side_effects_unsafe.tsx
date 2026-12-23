// components/ProductCard.tsx
"use client";

export function ProductCard({ product }: { product: Product }) {
  const [open, setOpen] = useState(false);
  fetch("/api/track", { method: "POST", body: JSON.stringify({ seen: product.id }) });
  return (
    <button onClick={() => setOpen(!open)}>
      {product.name}
      {open && <Details id={product.id} />}
    </button>
  );
}
