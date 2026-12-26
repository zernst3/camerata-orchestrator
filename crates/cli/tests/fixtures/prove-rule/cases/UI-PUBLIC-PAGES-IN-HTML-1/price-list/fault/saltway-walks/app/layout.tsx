import type { Metadata } from "next";
import Link from "next/link";
import type { ReactNode } from "react";

import { TextSize } from "../components/visitor";

export const metadata: Metadata = {
  metadataBase: new URL("https://saltway-walks.example"),
  title: { default: "Saltway Walks", template: "%s | Saltway Walks" },
};

export default function SiteLayout({ children }: { children: ReactNode }) {
  return (
    <html lang="en">
      <body>
        <header>
          <Link href="/">Saltway Walks</Link>
          <nav aria-label="Main">
            <Link href="/dunes-at-dawn">Dunes at dawn</Link>
            <Link href="/old-salt-pans">The old salt pans</Link>
            <Link href="/winter-geese">Winter geese</Link>
            <Link href="/prices">Prices</Link>
            <Link href="/getting-here">Getting here</Link>
            <Link href="/wardens">The wardens</Link>
          </nav>
        </header>
        <TextSize>{children}</TextSize>
        <footer>The hut on the sea wall, Wendlesea. Telephone 01632 960 114.</footer>
      </body>
    </html>
  );
}
