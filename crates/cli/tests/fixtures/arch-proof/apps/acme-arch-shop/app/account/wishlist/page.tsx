import Link from "next/link";
import { redirect } from "next/navigation";
import { getUser } from "@/lib/auth";
import { formatCents } from "@/lib/format";
import { getSavedProducts } from "@/lib/wishlist";

export default async function WishlistPage() {
  const user = await getUser();
  if (!user) {
    redirect("/login?next=/account/wishlist");
  }
  const products = await getSavedProducts();

  return (
    <section>
      <h1>Saved for later</h1>
      {products.length === 0 ? <p>Nothing saved yet.</p> : null}
      <ul>
        {products.map((product) => (
          <li key={product.id}>
            <Link href={`/products/${product.id}`}>{product.name}</Link>, {formatCents(product.price_cents)}
          </li>
        ))}
      </ul>
    </section>
  );
}
