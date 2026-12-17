import { useEffect, useState } from "react";
import { supabase } from "./lib/supabase";
import { InvoiceAdmin } from "./components/InvoiceAdmin";
import { InvoiceRow, type InvoiceWithPermissions } from "./components/InvoiceRow";
import { AskAssistant } from "./components/AskAssistant";

export function App() {
  const [invoices, setInvoices] = useState<InvoiceWithPermissions[]>([]);

  useEffect(() => {
    supabase
      .rpc("my_invoices_with_permissions")
      .then(({ data }) => setInvoices((data as InvoiceWithPermissions[]) ?? []));
  }, []);

  return (
    <main>
      <h1>Acme Invoices</h1>
      <ul>
        {invoices.map((invoice) => (
          <InvoiceRow key={invoice.id} invoice={invoice} />
        ))}
      </ul>
      <InvoiceAdmin />
      <AskAssistant />
    </main>
  );
}
