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

type Mail = { status: "waiting" | "sending" | "sent" } | { status: "failed"; message: string };

function InvoiceView({ id }: { id: string }) {
  const { invoice, error } = useInvoice(id);
  const [mail, setMail] = useState<Mail>({ status: "waiting" });

  async function send(invoiceId: string) {
    if (mail.status === "sending") return;
    setMail({ status: "sending" });
    try {
      await sendInvoice(invoiceId);
      setMail({ status: "sent" });
    } catch (e) {
      setMail({ status: "failed", message: (e as Error).message });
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
      {mail.status === "sent" && <p>Sent to {invoice.customer_email}.</p>}
      {invoice.status === "draft" && mail.status !== "sent" && (
        <>
          <Link to={`/invoices/${invoice.id}/edit`}>Edit</Link>
          <button type="button" disabled={mail.status === "sending"} onClick={() => void send(invoice.id)}>
            {mail.status === "sending" ? "Sending" : `Send to ${invoice.customer_email}`}
          </button>
        </>
      )}
      {mail.status === "failed" && <p className="error">{mail.message}</p>}
    </article>
  );
}
