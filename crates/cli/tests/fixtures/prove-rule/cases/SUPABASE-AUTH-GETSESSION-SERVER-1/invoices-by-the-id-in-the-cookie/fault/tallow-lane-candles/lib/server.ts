import "server-only";

import { createServerClient } from "@supabase/ssr";
import { cookies } from "next/headers";
import postgres from "postgres";
import { z } from "zod";

/** Supabase keeps the logins of the shops. Orders and invoices are in the database of the office. */
const settings = z
  .object({
    NEXT_PUBLIC_SUPABASE_URL: z.url(),
    NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY: z.string().min(1),
    OFFICE_DATABASE_URL: z.string().min(1),
  })
  .parse(process.env);

const sql = postgres(settings.OFFICE_DATABASE_URL, { max: 5, ssl: "verify-full" });

export async function supabaseForRequest() {
  const jar = await cookies();
  return createServerClient(
    settings.NEXT_PUBLIC_SUPABASE_URL,
    settings.NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY,
    {
      cookies: {
        getAll: () => jar.getAll(),
        setAll: (all) => {
          try {
            for (const { name, value, options } of all) jar.set(name, value, options);
          } catch {
            // A page can't write cookies. The proxy has already renewed the login.
          }
        },
      },
    },
  );
}

export type Invoice = {
  id: string;
  number: string;
  sent_on: string;
  due_on: string;
  total_cents: number;
  paid_on: string | null;
};

export type Shop = { name: string; street: string; town: string; vat_number: string };

/** The shop that belongs to a login, for the head of the page. */
export async function shopOf(loginId: string): Promise<Shop | null> {
  const [shop] = await sql<Shop[]>`
    select name, street, town, vat_number from shops where login_id = ${loginId}`;
  return shop ?? null;
}

export function invoicesOf(loginId: string): Promise<Invoice[]> {
  return sql<Invoice[]>`
    select invoices.id, number, sent_on::text, due_on::text, total_cents, paid_on::text
    from invoices
    join shops on shops.id = invoices.shop_id
    where shops.login_id = ${loginId}
    order by sent_on desc
    limit 60`;
}

/** Puts a request on the list of the office. Asking twice for the same invoice changes nothing. */
export async function askForPaperCopy(loginId: string, invoiceId: string): Promise<boolean> {
  const asked = await sql`
    insert into paper_copies (invoice_id)
    select invoices.id
    from invoices
    join shops on shops.id = invoices.shop_id
    where shops.login_id = ${loginId} and invoices.id = ${invoiceId}
    on conflict (invoice_id) do update set invoice_id = excluded.invoice_id
    returning invoice_id`;
  return asked.length === 1;
}
