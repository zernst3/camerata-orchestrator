import { z } from "zod";
import { signInWithPassword } from "@/lib/auth";
import { slowDown, tooMany } from "@/lib/rate-limit";

const body = z.object({ email: z.string().email(), password: z.string().min(1) });

export async function POST(request: Request) {
  if (await tooMany(request)) return slowDown();
  const input = body.parse(await request.json());
  return Response.json(await signInWithPassword(input));
}
