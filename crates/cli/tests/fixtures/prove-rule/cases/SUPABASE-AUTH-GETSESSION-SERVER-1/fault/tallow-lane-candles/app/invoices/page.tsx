import type { Metadata } from "next";
import { redirect } from "next/navigation";
import { z } from "zod";

import {
  askForPaperCopy,
  type Invoice,
  invoicesOf,
  shopOf,
  supabaseForRequest,
} from "@/lib/server";

export const metadata: Metadata = { title: "Your invoices" };

const euros = new Intl.NumberFormat("en-IE", { style: "currency", currency: "EUR" });

/** Dates come from the database as 2026-11-30. They have no time, so none may shift them. */
const day = new Intl.DateTimeFormat("en-GB", { dateStyle: "medium", timeZone: "UTC" });

function stateOf(invoice: Invoice, today: string): string {
  if (invoice.paid_on) return `paid on ${day.format(new Date(invoice.paid_on))}`;
  if (invoice.due_on < today) return "overdue";
  return `due on ${day.format(new Date(invoice.due_on))}`;
}

function openCents(invoices: Invoice[]): number {
  return invoices
    .filter((invoice) => !invoice.paid_on)
    .reduce((sum, invoice) => sum + invoice.total_cents, 0);
}

async function sendPaperCopy(form: FormData) {
  "use server";
  const supabase = await supabaseForRequest();
  const { data } = await supabase.auth.getClaims();
  if (!data) redirect("/sign-in");
  const invoice = z.uuid().safeParse(form.get("invoice"));
  const asked = invoice.success && (await askForPaperCopy(data.claims.sub, invoice.data));
  redirect(asked ? "/invoices?copy=asked" : "/invoices?copy=unknown");
}

export default async function Invoices({
  searchParams,
}: {
  searchParams: Promise<{ copy?: string }>;
}) {
  const supabase = await supabaseForRequest();
  const { data } = await supabase.auth.getSession();
  if (!data.session) redirect("/sign-in");
  const loginId = data.session.user.id;

  const [shop, invoices, { copy }] = await Promise.all([
    shopOf(loginId),
    invoicesOf(loginId),
    searchParams,
  ]);
  if (!shop) {
    return (
      <main>
        <h1>Almost there</h1>
        <p>We are still connecting this login with your shop. We will write to you when it is done.</p>
      </main>
    );
  }

  const today = new Intl.DateTimeFormat("en-CA", { timeZone: "Europe/Dublin" }).format(new Date());
  return (
    <main>
      <h1>Invoices for {shop.name}</h1>
      <address>
        {shop.street}, {shop.town}
        <br />
        VAT number {shop.vat_number}
      </address>
      {copy === "asked" && <p role="status">The copy leaves our office with the next post.</p>}
      {copy === "unknown" && <p role="alert">We could not find this invoice.</p>}
      <p>Still to be paid: {euros.format(openCents(invoices) / 100)}</p>
      <table>
        <thead>
          <tr>
            <th>Number</th>
            <th>Sent</th>
            <th>Total</th>
            <th>State</th>
            <th>On paper</th>
          </tr>
        </thead>
        <tbody>
          {invoices.map((invoice) => (
            <tr key={invoice.id}>
              <td>{invoice.number}</td>
              <td>{day.format(new Date(invoice.sent_on))}</td>
              <td>{euros.format(invoice.total_cents / 100)}</td>
              <td>{stateOf(invoice, today)}</td>
              <td>
                <form action={sendPaperCopy}>
                  <input type="hidden" name="invoice" value={invoice.id} />
                  <button>Send by post</button>
                </form>
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </main>
  );
}
