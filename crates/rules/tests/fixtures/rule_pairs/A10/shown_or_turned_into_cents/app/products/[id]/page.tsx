import { readProduct } from "@/lib/products";

export default async function ProductPage({ params }: { params: Promise<{ id: string }> }) {
  const product = await readProduct((await params).id);
  return (
    <p>
      {product.name}: <b>{product.price.toFixed(2)} EUR</b>
    </p>
  );
}
