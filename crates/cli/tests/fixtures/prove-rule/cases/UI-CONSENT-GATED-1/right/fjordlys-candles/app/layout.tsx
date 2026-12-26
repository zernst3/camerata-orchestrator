import type { Metadata } from "next";
import Link from "next/link";
import type { ReactNode } from "react";
import { ConsentProvider, Statistics } from "@/components/consent";
import { Newsletter } from "@/components/newsletter";

export const metadata: Metadata = {
  title: { default: "Fjordlys Candles", template: "%s | Fjordlys Candles" },
  description: "Candles from rapeseed wax, poured by hand in Aarhus and sent all over Europe.",
};

const measurementId = process.env.NEXT_PUBLIC_GA_MEASUREMENT_ID;

export default function RootLayout({ children }: { children: ReactNode }) {
  return (
    <html lang="en">
      <body>
        <ConsentProvider>
          <header>
            <Link href="/">Fjordlys Candles</Link>
            <nav aria-label="Shop">
              <Link href="/candles">Candles</Link>
              <Link href="/refills">Refills</Link>
              <Link href="/cart">Cart</Link>
            </nav>
          </header>
          <main>{children}</main>
          <footer>
            <Newsletter />
            <p>
              Fjordlys ApS, Aarhus, Denmark. <Link href="/privacy">Privacy</Link>
            </p>
          </footer>
          {measurementId && <Statistics measurementId={measurementId} />}
        </ConsentProvider>
      </body>
    </html>
  );
}
