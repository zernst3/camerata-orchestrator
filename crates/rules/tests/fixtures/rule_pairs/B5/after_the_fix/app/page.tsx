import { invoiceLines } from "../features/billing";
import { orderTotal } from "../features/checkout/total";

const EXAMPLE_ITEMS = [1900, 400];

const euros = new Intl.NumberFormat("de-DE", { style: "currency", currency: "EUR" });

export default function Prices() {
  const total = orderTotal(EXAMPLE_ITEMS);
  const lines = invoiceLines(EXAMPLE_ITEMS.reduce((sum, cents) => sum + cents, 0));
  return (
    <main>
      <h1>An example</h1>
      <ul>
        {lines.map((line) => (
          <li key={line.label}>
            {line.label}: {euros.format(line.cents / 100)}
          </li>
        ))}
      </ul>
      <p>Together {euros.format(total / 100)}</p>
    </main>
  );
}
