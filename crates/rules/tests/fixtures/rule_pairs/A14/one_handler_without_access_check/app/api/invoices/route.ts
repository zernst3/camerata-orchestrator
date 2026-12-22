import { listInvoices } from "@/lib/invoices";

export async function GET() {
  return Response.json(await listInvoices({ limit: 50 }));
}
