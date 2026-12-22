import { Prisma } from "@prisma/client";
import { db } from "@/lib/db";
import { stripe } from "@/lib/stripe";

export async function POST(request: Request) {
  const body = await request.text();
  const signature = request.headers.get("stripe-signature") ?? "";
  let event;
  try {
    event = stripe.webhooks.constructEvent(body, signature, process.env.STRIPE_WEBHOOK_SECRET!);
  } catch {
    return new Response(null, { status: 400 });
  }
  if (event.type !== "invoice.paid") return new Response(null, { status: 200 });

  const invoiceId = event.data.object.id;
  try {
    await db.$transaction([
      db.processedEvent.create({ data: { id: event.id } }),
      db.invoice.update({ where: { providerId: invoiceId }, data: { paid: true } }),
    ]);
  } catch (error) {
    // The id is unique: this event was applied before.
    const repeated = error instanceof Prisma.PrismaClientKnownRequestError && error.code === "P2002";
    if (!repeated) throw error;
  }
  return new Response(null, { status: 200 });
}
