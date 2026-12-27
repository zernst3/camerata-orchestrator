import { useEffect, useState, type FormEvent } from "react";
import { useNavigate, useParams } from "react-router-dom";
import { getInvoice, saveInvoice } from "../api/invoices";
import type { InvoiceLine } from "../types";

const MAX_DISCOUNT = 20;

// A new line has no id until it is saved, so each row gets a key of its own when it is made.
type EditedLine = InvoiceLine & { key: string };
const withKey = (line: InvoiceLine): EditedLine => ({ ...line, key: crypto.randomUUID() });

export function InvoiceEditor() {
  const { id = "" } = useParams();
  const navigate = useNavigate();
  const [lines, setLines] = useState<EditedLine[]>([]);
  const [discount, setDiscount] = useState(0);
  const [dueOn, setDueOn] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  // The form is shown only for an invoice that loaded: a save replaces every line.
  const [loaded, setLoaded] = useState(false);
  const [loadError, setLoadError] = useState<string | null>(null);

  useEffect(() => {
    // Moving to another invoice drops the answer for the one before.
    let current = true;
    getInvoice(id)
      .then(({ invoice }) => {
        if (!current) return;
        setLines(invoice.lines.map(withKey));
        setDiscount(Number(invoice.discount_percent));
        setDueOn(invoice.due_on.slice(0, 10));
        setLoaded(true);
      })
      .catch((e: Error) => current && setLoadError(e.message));
    return () => {
      current = false;
    };
  }, [id]);

  async function save(event: FormEvent) {
    event.preventDefault();
    if (discount < 0 || discount > MAX_DISCOUNT) {
      setError(`A discount is between 0 and ${MAX_DISCOUNT} percent.`);
      return;
    }
    if (saving) return;
    setSaving(true);
    setError(null);
    try {
      await saveInvoice(id, { lines: lines.map(({ key: _key, ...line }) => line), discountPercent: discount, dueOn });
      navigate(`/invoices/${id}`);
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setSaving(false);
    }
  }

  function setLine(n: number, change: Partial<InvoiceLine>) {
    setLines((current) => current.map((line, i) => (i === n ? { ...line, ...change } : line)));
  }

  if (loadError) return <p className="error">{loadError}</p>;
  if (!loaded) return <p>Loading</p>;
  return (
    <form onSubmit={save}>
      <h1>Edit invoice</h1>
      {lines.map((line, n) => (
        <div key={line.key}>
          <input value={line.description} onChange={(e) => setLine(n, { description: e.target.value })} />
          <input
            type="number"
            min={1}
            step={1}
            value={line.quantity}
            onChange={(e) => setLine(n, { quantity: Math.max(1, Math.trunc(Number(e.target.value)) || 1) })}
          />
          <input
            type="number"
            min={0}
            step="0.01"
            aria-label="Price"
            value={line.unit_cents / 100}
            onChange={(e) => setLine(n, { unit_cents: Math.max(0, Math.round(Number(e.target.value) * 100) || 0) })}
          />
          <button type="button" onClick={() => setLines((current) => current.filter((_, i) => i !== n))}>
            Remove
          </button>
        </div>
      ))}
      <button
        type="button"
        onClick={() => setLines([...lines, withKey({ description: "", quantity: 1, unit_cents: 0 })])}
      >
        Add a line
      </button>
      <label>
        Discount (percent)
        <input
          type="number"
          min={0}
          max={MAX_DISCOUNT}
          step="0.01"
          value={discount}
          onChange={(e) => setDiscount(Number(e.target.value))}
        />
      </label>
      <label>
        Due on
        <input type="date" value={dueOn} onChange={(e) => setDueOn(e.target.value)} />
      </label>
      {error && <p className="error">{error}</p>}
      <button type="submit" disabled={saving}>
        Save
      </button>
    </form>
  );
}
