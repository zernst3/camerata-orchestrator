import { NextResponse } from "next/server";
import { requireAdmin } from "@/lib/auth";
import { supabaseAdmin } from "@/lib/supabase/admin";

// The admin's monthly export: one CSV with the orders of a month, their lines, the customers who
// joined in it, the products and the reviews written in it.

const MAX_ROWS = 5_000;

type Cell = string | number | null;
type Section = { title: string; header: string[]; rows: Cell[][] };

function csvCell(value: Cell): string {
  if (value === null) {
    return "";
  }
  const text = String(value);
  // A cell a spreadsheet would read as a formula starts with a quote mark.
  const safe = /^[=+\-@]/.test(text) ? `'${text}` : text;
  return /[",\n]/.test(safe) ? `"${safe.replace(/"/g, '""')}"` : safe;
}

function toCsv(sections: Section[]): string {
  return sections
    .map((section) =>
      [section.title, section.header.join(","), ...section.rows.map((row) => row.map(csvCell).join(","))].join("\n")
    )
    .join("\n\n");
}

// The first moment of the month and of the month after, in UTC.
function monthRange(month: string): { from: string; to: string } | null {
  if (!/^\d{4}-(0[1-9]|1[0-2])$/.test(month)) {
    return null;
  }
  const from = new Date(`${month}-01T00:00:00Z`);
  const to = new Date(from);
  to.setUTCMonth(to.getUTCMonth() + 1);
  return { from: from.toISOString(), to: to.toISOString() };
}

type OrderLine = { product_id: string; quantity: number; unit_price_cents: number };
type OrderRow = {
  id: string;
  user_id: string;
  status: string;
  total_cents: number;
  created_at: string;
  order_items: OrderLine[];
};

// The orders of the month with their lines, in one query.
async function readOrders(from: string, to: string): Promise<OrderRow[]> {
  const { data, error } = await supabaseAdmin
    .from("orders")
    .select("id, user_id, status, total_cents, created_at, order_items(product_id, quantity, unit_price_cents)")
    .gte("created_at", from)
    .lt("created_at", to)
    .order("created_at")
    .limit(MAX_ROWS);
  if (error) throw error;
  return data;
}

function ordersSection(orders: OrderRow[]): Section {
  return {
    title: "Orders",
    header: ["id", "customer", "status", "total_cents", "placed"],
    rows: orders.map((o) => [o.id, o.user_id, o.status, o.total_cents, o.created_at]),
  };
}

async function orderLinesSection(orders: OrderRow[]): Promise<Section> {
  const rows: Cell[][] = orders.flatMap((order) =>
    order.order_items.map((item) => [order.id, item.product_id, item.quantity, item.unit_price_cents])
  );
  return { title: "Order lines", header: ["order_id", "product_id", "quantity", "unit_price_cents"], rows };
}

async function customersSection(from: string, to: string): Promise<Section> {
  const { data, error } = await supabaseAdmin
    .from("profiles")
    .select("id, email, display_name, created_at")
    .gte("created_at", from)
    .lt("created_at", to)
    .order("created_at")
    .limit(MAX_ROWS);
  if (error) throw error;
  return {
    title: "Customers",
    header: ["id", "email", "name", "joined"],
    rows: data.map((c) => [c.id, c.email, c.display_name, c.created_at]),
  };
}

async function productsSection(): Promise<Section> {
  const { data, error } = await supabaseAdmin
    .from("products")
    .select("id, name, price_cents, stock, units_sold")
    .order("name")
    .limit(MAX_ROWS);
  if (error) throw error;
  return {
    title: "Products",
    header: ["id", "name", "price_cents", "stock", "units_sold"],
    rows: data.map((p) => [p.id, p.name, p.price_cents, p.stock, p.units_sold]),
  };
}

async function reviewsSection(from: string, to: string): Promise<Section> {
  const { data, error } = await supabaseAdmin
    .from("reviews")
    .select("id, product_id, rating, created_at")
    .gte("created_at", from)
    .lt("created_at", to)
    .order("created_at")
    .limit(MAX_ROWS);
  if (error) throw error;
  return {
    title: "Reviews",
    header: ["id", "product_id", "rating", "written"],
    rows: data.map((r) => [r.id, r.product_id, r.rating, r.created_at]),
  };
}

export async function GET(request: Request) {
  const admin = await requireAdmin();
  if (!admin) {
    return NextResponse.json({ error: "Forbidden" }, { status: 403 });
  }
  const month = new URL(request.url).searchParams.get("month") ?? "";
  const range = monthRange(month);
  if (!range) {
    return NextResponse.json({ error: "Give the month as YYYY-MM" }, { status: 400 });
  }

  const [orders, customers, products, reviews] = await Promise.all([
    readOrders(range.from, range.to),
    customersSection(range.from, range.to),
    productsSection(),
    reviewsSection(range.from, range.to),
  ]);
  const lines = await orderLinesSection(orders);

  return new NextResponse(toCsv([ordersSection(orders), lines, customers, products, reviews]), {
    headers: {
      "Content-Type": "text/csv; charset=utf-8",
      "Content-Disposition": `attachment; filename="acme-${month}.csv"`,
      "Cache-Control": "no-store",
    },
  });
}
