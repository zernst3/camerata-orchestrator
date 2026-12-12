import { supabase } from "../lib/supabase";

// One row of the invoice list.
export type InvoiceWithPermissions = {
  id: string;
  amount_cents: number;
  status: string;
  can_void: boolean;
};

export function InvoiceRow({ invoice }: { invoice: InvoiceWithPermissions }) {
  async function voidInvoice() {
    await supabase.rpc("void_invoice", { p_invoice: invoice.id });
  }

  return (
    <li>
      {(invoice.amount_cents / 100).toFixed(2)} {invoice.status}
      {invoice.can_void && <button onClick={voidInvoice}>Void</button>} {/* planted: invoice-row-uses-server-permission-twin */}
    </li>
  );
}
