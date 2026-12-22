import { redirect } from "next/navigation";
import { requireAdmin } from "@/lib/auth";
import { OrdersTable } from "./OrdersTable";

export default async function AdminOrdersPage() {
  const admin = await requireAdmin();
  if (!admin) {
    redirect("/");
  }
  return (
    <section>
      <h1>Orders</h1>
      <OrdersTable />
    </section>
  );
}
