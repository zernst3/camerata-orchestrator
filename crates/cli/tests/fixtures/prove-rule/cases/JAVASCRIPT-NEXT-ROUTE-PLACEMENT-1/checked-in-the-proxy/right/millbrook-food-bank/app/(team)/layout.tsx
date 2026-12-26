import { ClerkProvider, UserButton } from "@clerk/nextjs";
import { auth } from "@clerk/nextjs/server";
import type { Metadata } from "next";
import Link from "next/link";
import type { ReactNode } from "react";

import { openingTimes } from "@/lib/roster";

export const metadata: Metadata = { title: "Millbrook food bank" };

export default async function TeamLayout({ children }: { children: ReactNode }) {
  const { userId, redirectToSignIn } = await auth();
  if (!userId) {
    return redirectToSignIn();
  }
  const times = await openingTimes();
  return (
    <html lang="en">
      <body>
        <ClerkProvider>
          <header>
            <Link href="/volunteers">Volunteers</Link> <UserButton />
          </header>
          <main>{children}</main>
          <footer>
            {times.map((time) => (
              <span key={time.weekday}>
                {time.weekday} {time.opens} to {time.closes}{" "}
              </span>
            ))}
          </footer>
        </ClerkProvider>
      </body>
    </html>
  );
}
