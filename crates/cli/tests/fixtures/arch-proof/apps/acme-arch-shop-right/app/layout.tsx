import type { Metadata } from "next";
import Script from "next/script";
import Link from "next/link";
import "./globals.css";
import { env } from "@/lib/env";

export const metadata: Metadata = {
  title: "Acme Shop",
  description: "Everyday goods, delivered.",
};

const analyticsId = env.NEXT_PUBLIC_ANALYTICS_ID;

export default function RootLayout({ children }: { children: React.ReactNode }) {
  return (
    <html lang="en">
      <body>
        <header className="site-header">
          <Link href="/" className="logo">
            Acme Shop
          </Link>
          <nav>
            <Link href="/cart">Cart</Link>
            <Link href="/account">Account</Link>
          </nav>
        </header>
        <main>{children}</main>
        {analyticsId ? (
          <Script src={`https://events.tallyho.example/tag.js?id=${analyticsId}`} strategy="afterInteractive" />
        ) : null}
      </body>
    </html>
  );
}
