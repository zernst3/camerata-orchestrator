import { Link } from "react-router-dom";
import { Problem } from "../components/Problem";
import { useApi } from "../lib/useApi";
import { euros, onDay } from "../lib/words";

interface Invoice {
  id: string;
  number: string;
  total_cents: number;
  state: "open" | "paid" | "void";
  due_date: string;
}

const WORDS = { open: "Open", paid: "Paid", void: "Taken back" };

export function Invoices() {
  const { data, problem } = useApi<{ invoices: Invoice[] }>("/invoices/mine");
  return (
    <>
      <h1>Invoices</h1>
      <Problem text={problem} />
      <table>
        <thead>
          <tr>
            <th>Number</th>
            <th>Amount</th>
            <th>Pay by</th>
            <th>State</th>
          </tr>
        </thead>
        <tbody>
          {data?.invoices.map((invoice) => (
            <tr key={invoice.id}>
              <td>
                <Link to={`/account/invoices/${invoice.id}`}>{invoice.number}</Link>
              </td>
              <td>{euros(invoice.total_cents)}</td>
              <td>{onDay(invoice.due_date)}</td>
              <td>{WORDS[invoice.state]}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </>
  );
}
