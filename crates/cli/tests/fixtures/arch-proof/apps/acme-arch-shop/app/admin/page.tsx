import Link from "next/link";
import { redirect } from "next/navigation";
import { requireAdmin } from "@/lib/auth";
import { supabaseAdmin } from "@/lib/supabase/admin";
import { formatCents, formatDate } from "@/lib/format";

export default async function AdminDashboardPage() {
  const admin = await requireAdmin();
  if (!admin) {
    redirect("/");
  }

  const { data: paidOrders } = await supabaseAdmin
    .from("orders")
    .select("total_cents")
    .in("status", ["paid", "shipped", "delivered"]);
  const revenueCents = (paidOrders ?? []).reduce((sum, order) => sum + order.total_cents, 0);

  const { data: lowStock } = await supabaseAdmin
    .from("products")
    .select("id, name, stock")
    .lt("stock", 5)
    .order("stock")
    .limit(20);

  const { data: recentOrders } = await supabaseAdmin
    .from("orders")
    .select("id, status, total_cents, created_at")
    .order("created_at", { ascending: false })
    .limit(10);

  const toShip = (recentOrders ?? []).filter((order) => order.status === "paid");

  return (
    <section>
      <h1>Dashboard</h1>
      <p>Revenue to date: {formatCents(revenueCents)}</p>
      <p>{toShip.length} of the latest orders are waiting to ship.</p>
      <h2>Low stock</h2>
      <ul>
        {(lowStock ?? []).map((product) => (
          <li key={product.id}>
            {product.name}: {product.stock}
          </li>
        ))}
      </ul>
      <h2>Recent orders</h2>
      <ul>
        {(recentOrders ?? []).map((order) => (
          <li key={order.id}>
            {formatDate(order.created_at)}, {formatCents(order.total_cents)}, {order.status}
          </li>
        ))}
      </ul>
      <Link href="/admin/orders">All orders</Link>
    </section>
  );
}
