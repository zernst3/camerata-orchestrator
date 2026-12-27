import { useState } from "react";
import { Link, useParams } from "react-router-dom";
import { Barcode } from "../components/Barcode";
import { useInvoice } from "../hooks/useInvoice";
import { sendInvoice } from "../api/invoices";

// Keyed by the invoice's id: moving to another invoice starts a new page, so the sent state of
// one never shows on another.
export function InvoicePage() {
  const { id = "" } = useParams();
  return <InvoiceView key={id} id={id} />;
}

function InvoiceView({ id }: { id: string }) {
  const { invoice, error } = useInvoice(id);
  const [sending, setSending] = useState(false);
  const [sent, setSent] = useState(false);
  const [sendError, setSendError] = useState<string | null>(null);

  async function send(invoiceId: string) {
    if (sending) return;
    setSending(true);
    setSendError(null);
    try {
      await sendInvoice(invoiceId);
      setSent(true);
    } catch (e) {
      setSendError((e as Error).message);
    } finally {
      setSending(false);
    }
  }

  if (error) return <p className="error">{error}</p>;
  if (!invoice) return <p>Loading</p>;
  return (
    <article>
      <h1>Invoice {invoice.number}</h1>
      <Barcode text={invoice.number} />
      <p>
        {invoice.customer_name}, due {invoice.dueLabel}
      </p>
      <table>
        <tbody>
          {invoice.lines.map((line, n) => (
            <tr key={line.id ?? n}>
              <td>{line.description}</td>
              <td>{line.quantity}</td>
            </tr>
          ))}
        </tbody>
      </table>
      <p>Total {invoice.totalLabel}</p>
      {sent && <p>Sent to {invoice.customer_email}.</p>}
      {invoice.status === "draft" && !sent && (
        <>
          <Link to={`/invoices/${invoice.id}/edit`}>Edit</Link>
          <button type="button" disabled={sending} onClick={() => void send(invoice.id)}>
            {sending ? "Sending" : `Send to ${invoice.customer_email}`}
          </button>
        </>
      )}
      {sendError && <p className="error">{sendError}</p>}
    </article>
  );
}
