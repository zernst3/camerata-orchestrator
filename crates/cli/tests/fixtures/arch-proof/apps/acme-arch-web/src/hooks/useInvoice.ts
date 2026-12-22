import { useEffect, useState } from "react";
import { getInvoice } from "../api/invoices";
import type { Invoice } from "../types";

export type InvoiceView = Invoice & { dueLabel: string; totalLabel: string };

const money = new Intl.NumberFormat("en-US", { style: "currency", currency: "USD" });
// The due date is a calendar day ("2026-03-03"), read as midnight in UTC, so it is shown in UTC:
// in the viewer's own zone it would be the day before anywhere west of UTC.
const day = new Intl.DateTimeFormat("en-US", { dateStyle: "medium", timeZone: "UTC" });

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
