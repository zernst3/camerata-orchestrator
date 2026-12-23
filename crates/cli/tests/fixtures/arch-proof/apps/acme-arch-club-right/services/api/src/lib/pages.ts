import { publicAddress } from "./public-address.js";

const LONGEST_HEAD = 60_000;

export interface PageCard {
  address: string;
  title: string;
}

/** The title of a page, for the little card under a message that holds a link. */
export async function readPage(address: string): Promise<PageCard | null> {
  const res = await fetch(await publicAddress(address), {
    headers: { Accept: "text/html" },
    redirect: "error",
    signal: AbortSignal.timeout(4_000),
  });
  if (!res.ok || !res.body) return null;

  const decoder = new TextDecoder();
  let head = "";
  for await (const part of res.body) {
    head += decoder.decode(part, { stream: true });
    if (head.length >= LONGEST_HEAD || head.includes("</title>")) break;
  }
  const title = /<title[^>]*>([^<]*)<\/title>/i.exec(head)?.[1]?.trim();
  return title ? { address, title: title.slice(0, 200) } : null;
}
