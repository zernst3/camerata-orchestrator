import { z } from "zod";
import { signInWithCode } from "@/lib/auth";

const body = z.object({ email: z.string().email(), code: z.string().length(6) });

export async function POST(request: Request) {
  const input = body.parse(await request.json());
  return Response.json(await signInWithCode(input));
}
