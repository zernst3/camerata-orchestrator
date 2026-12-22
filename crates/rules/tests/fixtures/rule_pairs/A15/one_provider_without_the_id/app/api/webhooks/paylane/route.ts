import { db } from "@/lib/db";
import { readSignedEvent } from "@/lib/paylane";

export async function POST(request: Request) {
  const event = await readSignedEvent(request);
  if (!event) return new Response(null, { status: 400 });

  await db.account.update({
    where: { id: event.accountId },
    data: { credits: { increment: event.credits } },
  });
  return new Response(null, { status: 200 });
}
