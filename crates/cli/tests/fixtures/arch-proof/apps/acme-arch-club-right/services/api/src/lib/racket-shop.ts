import { config } from "../config.js";

const TIMEOUT_MS = 6_000;

/** The racket shop next door. Members get their club price there. */
export class RacketShop {
  readonly headers: Record<string, string> = { "X-Club-Key": config.PARTNER_KEY };

  async get(path: string): Promise<unknown> {
    const res = await fetch(new URL(path, config.PARTNER_URL), {
      headers: this.headers,
      signal: AbortSignal.timeout(TIMEOUT_MS),
    });
    if (!res.ok) throw new Error(`the racket shop answered ${res.status} to ${path}`);
    return res.json();
  }

  async post(path: string, body: unknown): Promise<unknown> {
    const res = await fetch(new URL(path, config.PARTNER_URL), {
      method: "POST",
      headers: { ...this.headers, "Content-Type": "application/json" },
      body: JSON.stringify(body),
      signal: AbortSignal.timeout(TIMEOUT_MS),
    });
    if (!res.ok) throw new Error(`the racket shop answered ${res.status} to ${path}`);
    return res.json();
  }
}

/** A client that speaks for one member. */
export function racketShopFor(ticket: string): RacketShop {
  const shop = new RacketShop();
  shop.headers.Authorization = `Bearer ${ticket}`;
  return shop;
}
