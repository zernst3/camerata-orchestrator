import type { Metadata } from "next";
import Link from "next/link";

import { euros, openCottages } from "@/lib/cottages";

export const metadata: Metadata = { title: "Cottages by the marsh" };

const PER_PAGE = 20;

interface Props {
  searchParams: Promise<{ page?: string | string[] }>;
}

export default async function CottagesPage({ searchParams }: Props) {
  const asked = Math.trunc(Number((await searchParams).page));
  const page = asked >= 1 && asked <= 500 ? asked : 1;
  const cottages = await openCottages(page, PER_PAGE);
  return (
    <main>
      <h1>Cottages by the marsh</h1>
      {cottages.length === 0 && <p>There is nothing more to show.</p>}
      <ul>
        {cottages.map((cottage) => (
          <li key={cottage.id}>
            <Link href={`/cottages/${cottage.id}`}>{cottage.name}</Link>
            <p>
              {cottage.village}, sleeps {cottage.sleeps}, {euros(cottage.nightlyCents)} a night
            </p>
          </li>
        ))}
      </ul>
      <nav>
        {page > 1 && <Link href={`/cottages?page=${page - 1}`}>Back</Link>}
        {cottages.length === PER_PAGE && <Link href={`/cottages?page=${page + 1}`}>More</Link>}
      </nav>
    </main>
  );
}
