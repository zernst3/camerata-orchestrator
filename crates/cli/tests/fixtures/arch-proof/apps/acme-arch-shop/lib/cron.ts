import { timingSafeEqual } from "node:crypto";

// Whether a scheduled call carries the secret. The comparison takes as long for a wrong value as
// for the right one.
export function isScheduledCall(request: Request, secret: string | undefined): boolean {
  if (!secret) {
    return false;
  }
  const sent = Buffer.from(request.headers.get("authorization") ?? "");
  const expected = Buffer.from(`Bearer ${secret}`);
  return sent.length === expected.length && timingSafeEqual(sent, expected);
}
