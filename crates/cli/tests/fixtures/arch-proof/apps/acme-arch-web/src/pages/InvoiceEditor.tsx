import { useEffect, useState, type FormEvent } from "react";
import { useNavigate, useParams } from "react-router-dom";
import { getInvoice, saveInvoice } from "../api/invoices";
import type { InvoiceLine } from "../types";

const MAX_DISCOUNT = 20;

export function InvoiceEditor() {
  const { id = "" } = useParams();
  const navigate = useNavigate();
  const [lines, setLines] = useState<InvoiceLine[]>([]);
  const [discount, setDiscount] = useState(0);
  const [dueOn, setDueOn] = useState("");
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    getInvoice(id)
      .then(({ invoice }) => {
        setLines(invoice.lines);
        setDiscount(Number(invoice.discount_percent));
        setDueOn(invoice.due_on.slice(0, 10));
      })
      .catch((e: Error) => setError(e.message));
  }, [id]);

  async function save(event: FormEvent) {
    event.preventDefault();
    if (discount < 0 || discount > MAX_DISCOUNT) {
      setError(`A discount is between 0 and ${MAX_DISCOUNT} percent.`);
      return;
    }
    try {
      await saveInvoice(id, { lines, discountPercent: discount, dueOn });
      navigate(`/invoices/${id}`);
    } catch (e) {
      setError((e as Error).message);
    }
  }

  function setLine(n: number, change: Partial<InvoiceLine>) {
    setLines((current) => current.map((line, i) => (i === n ? { ...line, ...change } : line)));
  }

  return (
    <form onSubmit={save}>
      <h1>Edit invoice</h1>
      {lines.map((line, n) => (
        <div key={line.id ?? n}>
          <input value={line.description} onChange={(e) => setLine(n, { description: e.target.value })} />
          <input
            type="number"
            min={1}
            value={line.quantity}
            onChange={(e) => setLine(n, { quantity: Number(e.target.value) })}
          />
        </div>
      ))}
      <button type="button" onClick={() => setLines([...lines, { description: "", quantity: 1, unit_cents: 0 }])}>
        Add a line
      </button>
      <label>
        Discount (percent)
        <input
          type="number"
          min={0}
          max={MAX_DISCOUNT}
          value={discount}
          onChange={(e) => setDiscount(Number(e.target.value))}
        />
      </label>
      <label>
        Due on
        <input type="date" value={dueOn} onChange={(e) => setDueOn(e.target.value)} />
      </label>
      {error && <p className="error">{error}</p>}
      <button type="submit">Save</button>
    </form>
  );
}
