// src/lib/db.ts
import { Pool } from "pg";

export const db = new Pool({ connectionString: process.env.DATABASE_URL, max: 10 });

// src/services/customers.ts
import { db } from "../lib/db";

export async function customersOf(orgId: string) {
  const result = await db.query("select id, name from customers where org_id = $1", [orgId]);
  return result.rows;
}

// src/services/invoices.ts
import { Pool } from "pg";

class InvoiceService {
  private readonly pool = new Pool({ connectionString: process.env.DATABASE_URL, max: 10 });

  async openInvoices(orgId: string) {
    const result = await this.pool.query(
      "select id, number, amount_cents from invoices where org_id = $1 and paid_at is null",
      [orgId],
    );
    return result.rows;
  }
}

export const invoices = new InvoiceService();
