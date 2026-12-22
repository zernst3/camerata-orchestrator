import { notFound } from "next/navigation";
import { getProduct } from "@/lib/catalog";
import { formatCents } from "@/lib/format";
import { Reviews } from "@/components/Reviews";
import { WishlistButton } from "@/components/WishlistButton";
import { isInWishlist } from "@/lib/wishlist";

export default async function ProductPage({ params }: { params: Promise<{ id: string }> }) {
  const { id } = await params;
  const saved = isInWishlist(id);
  const product = await getProduct(id);
  if (!product) {
    notFound();
  }

  return (
    <article>
      <h1>{product.name}</h1>
      <p>{formatCents(product.price_cents)}</p>
      <p>{product.stock > 0 ? `${product.stock} in stock` : "Out of stock"}</p>
      <p>{product.description}</p>
      <WishlistButton productId={product.id} initialSaved={await saved} />
      <Reviews productId={product.id} />
    </article>
  );
}
