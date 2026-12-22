// Supabase's browser client as its documentation shows it. The library keeps the login itself.
import { createClient } from "@supabase/supabase-js";

export const supabase = createClient(
  import.meta.env.VITE_SUPABASE_URL,
  import.meta.env.VITE_SUPABASE_PUBLISHABLE_KEY,
);

export async function loadInvoices() {
  const { data } = await supabase.auth.getSession();
  return fetch("/api/invoices", {
    headers: { Authorization: `Bearer ${data.session?.access_token}` },
  });
}
