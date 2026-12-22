import { Ratelimit } from "@upstash/ratelimit";
import { Redis } from "@upstash/redis";

const limiter = new Ratelimit({ redis: Redis.fromEnv(), limiter: Ratelimit.slidingWindow(5, "1 m") });

export async function tooMany(request: Request) {
  const from = request.headers.get("x-real-ip") ?? "unknown";
  return !(await limiter.limit(from)).success;
}

export const slowDown = () =>
  Response.json({ error: { code: "RATE_LIMITED", message: "Please wait a minute." } }, { status: 429 });
