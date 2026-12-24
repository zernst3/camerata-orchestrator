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

type Charge = { id: string; status: "pending" | "succeeded" | "failed" };
type Payment = { id: string; status: string; reference: string; amount: number; currency: string };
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

// The key of the charge of an order. Checkout charges with it and the pending orders job looks
// the charge up with it, so both must build it here.
export function chargeKeyOf(orderId: string) {
  return `order-${orderId}`;
}

export const paylane = {
  charge(input: { amount: number; paymentMethod: string; email: string | undefined; idempotencyKey: string }) {
    return request<Charge>("/charges", {
      method: "POST",
      // Paylane charges a saved card only together with the customer it was saved for, so a
      // card id sent by the browser cannot charge another customer's card.
      body: {
        amount: input.amount,
        currency: "usd",
        payment_method: input.paymentMethod,
        customer_email: input.email,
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
  // The charge made with this key, if Paylane has one.
  async findCharge(idempotencyKey: string) {
    const { data } = await request<{ data: Charge[] }>(
      `/charges?idempotency_key=${encodeURIComponent(idempotencyKey)}`,
      { method: "GET" }
    );
    return data[0] ?? null;
  },
  // A payment the customer made on Paylane's own page.
  getPayment(id: string) {
    return request<Payment>(`/payments/${encodeURIComponent(id)}`, { method: "GET" });
  },
  async listPaymentMethods(email: string) {
    const { data } = await request<{ data: PaymentMethod[] }>(
      `/payment_methods?customer_email=${encodeURIComponent(email)}`,
      { method: "GET" }
    );
    return data;
  },
};
