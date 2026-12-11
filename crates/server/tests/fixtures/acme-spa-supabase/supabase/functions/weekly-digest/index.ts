// Weekly digest: the same report, with the key read from the function's environment.
import { createClient } from "npm:@supabase/supabase-js@2";

const serviceRoleKey = Deno.env.get("SUPABASE_SERVICE_ROLE_KEY")!; // planted: weekly-digest-key-from-environment-twin
const supabase = createClient(Deno.env.get("SUPABASE_URL")!, serviceRoleKey);

Deno.serve(async () => {
  const { data } = await supabase.from("invoice_totals").select("*");
  return new Response(JSON.stringify(data ?? []), {
    headers: { "Content-Type": "application/json" },
  });
});
