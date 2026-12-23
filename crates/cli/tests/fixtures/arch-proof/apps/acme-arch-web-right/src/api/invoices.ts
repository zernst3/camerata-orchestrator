import { apiFetch } from "./client";
import type { Invoice, InvoiceLine } from "../types";

export async function getInvoice(id: string) {
  return apiFetch<{ invoice: Invoice }>(`/api/invoices/${id}`);
}

export async function saveInvoice(
  id: string,
  draft: { lines: InvoiceLine[]; discountPercent: number; dueOn: string },
) {
  const data = await apiFetch<{ invoice: Invoice }>(`/api/invoices/${id}`, {
    method: "PUT",
    body: draft,
  });
  return data.invoice;
}

export async function sendInvoice(id: string) {
  const data = await apiFetch<{ invoice: Pick<Invoice, "id" | "status" | "sent_at"> }>(
    `/api/invoices/${id}/send`,
    { method: "POST" },
  );
  return data.invoice;
}
