import type { Metadata } from "next";
import Link from "next/link";
import type { ReactNode } from "react";

export const metadata: Metadata = {
  title: "Shifts at the Nordbad",
  description: "Shifts, swaps and hours of the lifeguards at the Nordbad",
};

export default function RootLayout({ children }: { children: ReactNode }) {
  return (
    <html lang="en">
      <body>
        <nav aria-label="Main">
          <Link href="/">Shifts</Link> <Link href="/timesheet">My hours</Link>
        </nav>
        <main>{children}</main>
      </body>
    </html>
  );
}
