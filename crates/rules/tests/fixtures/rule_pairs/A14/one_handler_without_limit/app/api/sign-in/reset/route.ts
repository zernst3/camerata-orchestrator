import { z } from "zod";
import { sendReset } from "@/lib/auth";
import { slowDown, tooMany } from "@/lib/rate-limit";

const body = z.object({ email: z.string().email() });

export async function POST(request: Request) {
  if (await tooMany(request)) return slowDown();
  const input = body.parse(await request.json());
  return Response.json(await sendReset(input));
}
