import type { Metadata } from "next";
import { notFound } from "next/navigation";

import { PlacesLeft, PriceList } from "../../components/visitor";
import pages from "../../content/pages.json";
import prices from "../../content/prices.json";

type Props = { params: Promise<{ page?: string[] }> };

export const dynamicParams = false;

export function generateStaticParams() {
  return pages.map(({ path }) => ({ page: path === "" ? [] : [path] }));
}

async function pageOf({ params }: Props) {
  const path = ((await params).page ?? []).join("/");
  return pages.find((page) => page.path === path) ?? notFound();
}

export async function generateMetadata(props: Props): Promise<Metadata> {
  const { path, title, description } = await pageOf(props);
  return { title, description, alternates: { canonical: `/${path}` }, openGraph: { title, description } };
}

export default async function ContentPage(props: Props) {
  const page = await pageOf(props);
  return (
    <main>
      <h1>{page.title}</h1>
      {page.text.map((paragraph) => (
        <p key={paragraph}>{paragraph}</p>
      ))}
      {page.walk && <PlacesLeft walk={page.walk} />}
      {page.prices && <PriceList prices={prices} />}
    </main>
  );
}
