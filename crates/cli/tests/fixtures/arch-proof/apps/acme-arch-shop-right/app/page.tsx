import Link from "next/link";
import { getCategories, getFeaturedProducts, getProducts } from "@/lib/catalog";
import { formatCents } from "@/lib/format";
import { ProductSearch } from "@/components/ProductSearch";
import { NewsletterForm } from "@/components/NewsletterForm";
import { RatingBadge } from "@/components/RatingBadge";
import { getRatings } from "@/lib/ratings";

export default async function HomePage({
  searchParams,
}: {
  searchParams: Promise<{ category?: string }>;
}) {
  const { category } = await searchParams;
  const [categories, products, featured] = await Promise.all([
    getCategories(),
    getProducts(category ?? null),
    getFeaturedProducts(),
  ]);
  const chosen = categories.find((c) => c.slug === category);
  // The ratings need the products shown, and come in one call for all of them.
  const ratings = await getRatings(products.map((product) => product.id));

  return (
    <>
      <ProductSearch />
      <section>
        <h2>Shop by category</h2>
        <ul>
          {categories.map((c) => (
            <li key={c.id}>
              <Link href={`/?category=${c.slug}`}>{c.name}</Link>
            </li>
          ))}
        </ul>
      </section>
      {chosen ? null : (
        <section>
          <h2>Featured</h2>
          <div className="grid">
            {featured.map((product) => (
              <Link key={product.id} href={`/products/${product.id}`}>
                <h3>{product.name}</h3>
                <p>{formatCents(product.price_cents)}</p>
              </Link>
            ))}
          </div>
        </section>
      )}
      <section>
        <h2>{chosen ? chosen.name : "New in"}</h2>
        <div className="grid">
          {products.map((product) => (
            <Link key={product.id} href={`/products/${product.id}`}>
              <h3>{product.name}</h3>
              <p>{formatCents(product.price_cents)}</p>
              <RatingBadge rating={ratings.get(product.id) ?? null} />
            </Link>
          ))}
        </div>
      </section>
      <NewsletterForm />
    </>
  );
}
