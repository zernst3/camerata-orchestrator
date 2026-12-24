// src/server/receipts.ts
import { Resend } from "resend";

type PaidOrder = { number: string; customerEmail: string; paidAt: Date };

const resend = new Resend(process.env.RESEND_API_KEY);

export async function sendReceipt(order: PaidOrder): Promise<void> {
  const paidAt = order.paidAt.toLocaleString("en-US", { timeZone: "UTC", timeZoneName: "short" });
  const { error } = await resend.emails.send({
    from: "Acme Shop <orders@acme.example>",
    to: order.customerEmail,
    subject: `Receipt for order ${order.number}`,
    text: `Thank you. We received your payment on ${paidAt}.`,
  });
  if (error) throw new Error(`receipt ${order.number}: ${error.name}`);
}
