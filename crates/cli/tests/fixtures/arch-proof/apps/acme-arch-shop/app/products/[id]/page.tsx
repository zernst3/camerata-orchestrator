import { notFound } from "next/navigation";
import { getProduct } from "@/lib/catalog";
import { formatCents } from "@/lib/format";
import { AskUs } from "@/components/AskUs";
import { Reviews } from "@/components/Reviews";
import { ShareProduct } from "@/components/ShareProduct";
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
      <ShareProduct productId={product.id} name={product.name} />
      <Reviews productId={product.id} />
      <AskUs />
    </article>
  );
}
