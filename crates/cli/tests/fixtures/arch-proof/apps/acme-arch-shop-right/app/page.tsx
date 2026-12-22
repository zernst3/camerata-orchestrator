import Link from "next/link";
import { getCategories, getProducts } from "@/lib/catalog";
import { formatCents } from "@/lib/format";
import { ProductSearch } from "@/components/ProductSearch";
import { NewsletterForm } from "@/components/NewsletterForm";

export default async function HomePage() {
  const [categories, products] = await Promise.all([getCategories(), getProducts()]);
  const featured = products.filter((product) => product.is_featured);

  return (
    <>
      <ProductSearch />
      <section>
        <h2>Shop by category</h2>
        <ul>
          {categories.map((category) => (
            <li key={category.id}>
              <Link href={`/?category=${category.slug}`}>{category.name}</Link>
            </li>
          ))}
        </ul>
      </section>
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
      <NewsletterForm />
    </>
  );
}
