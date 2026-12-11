// Monthly report: sums last month's paid invoices. The service role key is pasted into the code.
import { createClient } from "npm:@supabase/supabase-js@2";

const serviceRoleKey = "{{SERVICE_ROLE_JWT}}"; // planted: monthly-report-hardcoded-service-role-key
const supabase = createClient("https://acme-invoices.supabase.co", serviceRoleKey);

Deno.serve(async () => {
  const { data } = await supabase.from("invoice_totals").select("*");
  return new Response(JSON.stringify(data ?? []), {
    headers: { "Content-Type": "application/json" },
  });
});
