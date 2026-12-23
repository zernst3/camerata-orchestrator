import { PriceTable } from "@/components/PriceTable";
import { getProducts } from "@/lib/catalog";

export const metadata = { title: "Price list" };

export default async function PriceListPage() {
  const products = await getProducts(null);
  return (
    <section>
      <h1>Price list</h1>
      <PriceTable products={products} />
    </section>
  );
}
