import { useEffect } from "react";
import { useParams, useSearchParams } from "react-router-dom";
import { api } from "../api/client";
import { Problem } from "../components/Problem";
import { useMe } from "../lib/me";
import { useAction } from "../lib/useAction";
import { useApi } from "../lib/useApi";
import { euros, onDay } from "../lib/words";

interface Invoice {
  id: string;
  number: string;
  total_cents: number;
  state: "open" | "paid" | "void";
  due_on: string;
  name: string;
}

export function InvoicePage() {
  const { id = "" } = useParams();
  const [search] = useSearchParams();
  const session = search.get("session");
  const { me, reload: reloadMe } = useMe();
  const { data: invoice, problem, reload } = useApi<Invoice>(`/invoices/${encodeURIComponent(id)}`);

  const pay = useAction(async () => {
    const { url } = await api.post<{ url: string }>(`/payments/invoices/${id}`);
    window.location.assign(url);
  });
  const payWithCredit = useAction(async () => {
    await api.post(`/payments/invoices/${id}/credit`);
    reload();
    reloadMe();
  });
  const isOpen = invoice?.state === "open";

  // Back from the payment page: ask once whether the money is there.
  useEffect(() => {
    if (!session || !isOpen) return;
    api
      .post(`/payments/invoices/${id}/check`, { session })
      .then(reload)
      .catch((err: unknown) => console.info("the payment is still on its way", err));
  }, [id, isOpen, reload, session]);

  if (problem) return <Problem text={problem} />;
  if (!invoice) return <p className="soft">One moment...</p>;
  return (
    <>
      <h1>Invoice {invoice.number}</h1>
      <p>For {invoice.name}</p>
      <p>
        {euros(invoice.total_cents)}, to be paid by {onDay(invoice.due_on)}
      </p>
      {invoice.state === "paid" && <p role="status">This invoice is paid. Thank you.</p>}
      {invoice.state === "void" && <p>This invoice was taken back. There is nothing to pay.</p>}
      <Problem text={pay.problem ?? payWithCredit.problem} />
      {isOpen && (
        <button type="button" onClick={pay.run} disabled={pay.running || payWithCredit.running}>
          Pay by card
        </button>
      )}
      {isOpen && me.credit_cents >= invoice.total_cents && (
        <button type="button" onClick={payWithCredit.run} disabled={pay.running || payWithCredit.running}>
          Use my credit ({euros(me.credit_cents)})
        </button>
      )}
    </>
  );
}
