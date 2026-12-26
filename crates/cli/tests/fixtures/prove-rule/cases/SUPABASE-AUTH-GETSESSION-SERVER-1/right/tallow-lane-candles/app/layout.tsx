import type { Metadata } from "next";
import Link from "next/link";
import type { ReactNode } from "react";

import { supabaseForRequest } from "@/lib/server";

export const metadata: Metadata = {
  title: "Tallow Lane Candles for shops",
  description: "Beeswax and rapeseed candles from Tallow Lane, for shops and restaurants.",
};

export default async function Layout({ children }: { children: ReactNode }) {
  const supabase = await supabaseForRequest();
  const { data } = await supabase.auth.getSession();

  return (
    <html lang="en">
      <body>
        <header>
          <Link href="/">Tallow Lane Candles</Link>
          <nav>
            <Link href="/candles">Candles</Link>
            <Link href="/delivery">Delivery</Link>
            {data.session ? (
              <Link href="/invoices">Your invoices</Link>
            ) : (
              <Link href="/sign-in">Sign in</Link>
            )}
          </nav>
        </header>
        {children}
        <footer>Tallow Lane Candles, 4 Tallow Lane, Hexham</footer>
      </body>
    </html>
  );
}
