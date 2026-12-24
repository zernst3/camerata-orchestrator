// components/ProductCard.tsx
"use client";

export function ProductCard({ product }: { product: Product }) {
  const [open, setOpen] = useState(false);
  function toggle() {
    if (!open) fetch("/api/track", { method: "POST", body: JSON.stringify({ seen: product.id }) });
    setOpen(!open);
  }
  return (
    <button onClick={toggle}>
      {product.name}
      {open && <Details id={product.id} />}
    </button>
  );
}
