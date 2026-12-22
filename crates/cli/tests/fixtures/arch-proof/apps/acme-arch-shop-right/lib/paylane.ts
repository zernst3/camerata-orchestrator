import { env } from "@/lib/env";

const PAYLANE_API = "https://api.paylane.example/v1";
const TIMEOUT_MS = 15_000;

export class PaylaneError extends Error {
  constructor(
    public readonly status: number,
    message: string
  ) {
    super(message);
  }
}

type Charge = { id: string; status: string };
type PaymentMethod = { id: string; brand: string; last4: string };

async function request<T>(
  path: string,
  init: { method: "GET" | "POST"; body?: unknown; idempotencyKey?: string }
): Promise<T> {
  const res = await fetch(`${PAYLANE_API}${path}`, {
    method: init.method,
    headers: {
      "Content-Type": "application/json",
      Accept: "application/json",
      Authorization: `Bearer ${env.PAYLANE_SECRET_KEY}`,
      ...(init.idempotencyKey ? { "Idempotency-Key": init.idempotencyKey } : {}),
    },
    body: init.body === undefined ? undefined : JSON.stringify(init.body),
    signal: AbortSignal.timeout(TIMEOUT_MS),
  });
  if (!res.ok) {
    const detail = await res.text();
    throw new PaylaneError(res.status, `Paylane answered ${res.status}: ${detail.slice(0, 200)}`);
  }
  return res.json() as Promise<T>;
}

export const paylane = {
  charge(input: { amount: number; paymentMethod: string; email: string | undefined; idempotencyKey: string }) {
    return request<Charge>("/charges", {
      method: "POST",
      body: {
        amount: input.amount,
        currency: "usd",
        payment_method: input.paymentMethod,
        receipt_email: input.email,
      },
      idempotencyKey: input.idempotencyKey,
    });
  },
  refund(input: { charge: string; amount: number; idempotencyKey: string }) {
    return request<{ id: string }>("/refunds", {
      method: "POST",
      body: { charge: input.charge, amount: input.amount },
      idempotencyKey: input.idempotencyKey,
    });
  },
  async listPaymentMethods(email: string) {
    const { data } = await request<{ data: PaymentMethod[] }>(
      `/payment_methods?customer_email=${encodeURIComponent(email)}`,
      { method: "GET" }
    );
    return data;
  },
};
