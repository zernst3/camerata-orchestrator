import { useEffect, useState } from "react";
import { adminClient } from "../lib/adminClient";
import { supabase } from "../lib/supabase";

// Admin tools for invoices.
export function InvoiceAdmin() {
  const [role, setRole] = useState<string | null>(null);

  useEffect(() => {
    supabase.auth.getUser().then(async ({ data }) => {
      const { data: profile } = await supabase
        .from("profiles")
        .select("role")
        .eq("id", data.user?.id)
        .single();
      setRole(profile?.role ?? null);
    });
  }, []);

  const isAdmin = role === "admin" || role === "owner"; // planted: invoice-admin-decides-role-in-browser
  if (!isAdmin) {
    return null;
  }

  async function voidAllOpenInvoices() {
    await adminClient.from("invoices").update({ status: "void" }).eq("status", "open");
  }

  return <button onClick={voidAllOpenInvoices}>Void every open invoice</button>;
}
