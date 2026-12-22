import { Prisma } from "@prisma/client";
import { db } from "@/lib/db";
import { readSignedEvent } from "@/lib/paylane";

export async function POST(request: Request) {
  const event = await readSignedEvent(request);
  if (!event) return new Response(null, { status: 400 });

  try {
    await db.$transaction([
      db.processedEvent.create({ data: { id: `paylane:${event.id}` } }),
      db.account.update({
        where: { id: event.accountId },
        data: { credits: { increment: event.credits } },
      }),
    ]);
  } catch (error) {
    // The id is unique: this event was applied before.
    const repeated = error instanceof Prisma.PrismaClientKnownRequestError && error.code === "P2002";
    if (!repeated) throw error;
  }
  return new Response(null, { status: 200 });
}
