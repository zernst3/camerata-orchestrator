import { useEffect, useState } from "react";
import { getInvoice } from "../api/invoices";
import type { Invoice } from "../types";

export type InvoiceView = Invoice & { dueLabel: string; totalLabel: string };

const money = new Intl.NumberFormat("en-US", { style: "currency", currency: "USD" });
const day = new Intl.DateTimeFormat("en-US", { dateStyle: "medium" });

export function useInvoice(id: string) {
  const [invoice, setInvoice] = useState<InvoiceView | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let current = true;
    getInvoice(id)
      .then(({ invoice: data }) => {
        if (!current) return;
        const raw = data as Invoice & { due_date: string };
        setInvoice({
          ...data,
          dueLabel: day.format(new Date(raw.due_date)),
          totalLabel: money.format(data.total_cents / 100),
        });
      })
      .catch((e: Error) => current && setError(e.message));
    return () => {
      current = false;
    };
  }, [id]);

  return { invoice, error };
}
