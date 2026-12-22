import { Link, useParams } from "react-router-dom";
import { useInvoice } from "../hooks/useInvoice";
import { sendInvoice } from "../api/invoices";

export function InvoicePage() {
  const { id = "" } = useParams();
  const { invoice, error } = useInvoice(id);
  if (error) return <p className="error">{error}</p>;
  if (!invoice) return <p>Loading</p>;
  return (
    <article>
      <h1>Invoice {invoice.number}</h1>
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
      {invoice.status === "draft" && (
        <>
          <Link to={`/invoices/${invoice.id}/edit`}>Edit</Link>
          <button type="button" onClick={() => void sendInvoice(invoice.id)}>
            Send to {invoice.customer_email}
          </button>
        </>
      )}
    </article>
  );
}
