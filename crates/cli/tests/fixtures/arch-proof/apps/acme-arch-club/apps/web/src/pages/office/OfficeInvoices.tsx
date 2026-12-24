import { useState } from "react";
import { OPEN_INVOICES_PATH, invoicePaid, voidInvoice, voidInvoices, type OpenInvoice } from "../../api/office";
import { Problem } from "../../components/Problem";
import { useAction } from "../../lib/useAction";
import { useApi } from "../../lib/useApi";
import { euros, onDay } from "../../lib/words";

export function OfficeInvoices() {
  const { data, problem, reload } = useApi<{ invoices: OpenInvoice[] }>(OPEN_INVOICES_PATH);
  const [ticked, setTicked] = useState<string[]>([]);

  const takeBack = useAction(async (id: string) => {
    if (!window.confirm("Take this invoice back?")) return;
    await voidInvoice(id);
    reload();
  });
  const takeBackAll = useAction(async () => {
    if (!window.confirm(`Take ${ticked.length} invoices back?`)) return;
    await voidInvoices(ticked);
    setTicked([]);
    reload();
  });
  const paid = useAction(async (id: string) => {
    const reference = window.prompt("The text on the bank transfer");
    if (reference === null) return;
    await invoicePaid(id, reference);
    reload();
  });

  return (
    <>
      <h1>Open invoices</h1>
      <Problem text={problem ?? takeBack.problem ?? takeBackAll.problem ?? paid.problem} />
      <table>
        <tbody>
          {data?.invoices.map((invoice) => (
            <tr key={invoice.id}>
              <td>
                <input
                  type="checkbox"
                  aria-label={`Invoice ${invoice.number}`}
                  checked={ticked.includes(invoice.id)}
                  onChange={(event) =>
                    setTicked((old) =>
                      event.target.checked ? [...old, invoice.id] : old.filter((id) => id !== invoice.id),
                    )
                  }
                />
              </td>
              <td>{invoice.number}</td>
              <td>{invoice.name}</td>
              <td>{euros(invoice.total_cents)}</td>
              <td>{onDay(invoice.due_on)}</td>
              <td>
                <button type="button" className="plain" onClick={() => void paid.run(invoice.id)}>
                  Is paid
                </button>
                <button type="button" className="plain" onClick={() => void takeBack.run(invoice.id)}>
                  Take back
                </button>
              </td>
            </tr>
          ))}
        </tbody>
      </table>
      <button
        type="button"
        disabled={ticked.length === 0 || ticked.length > 50 || takeBackAll.running}
        onClick={takeBackAll.run}
      >
        Take the ticked ones back
      </button>
    </>
  );
}
