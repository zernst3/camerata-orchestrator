import { env } from "@/lib/env";

export async function reportError(error: unknown, context: Record<string, string> = {}) {
  const err = error instanceof Error ? error : new Error(String(error));
  try {
    await fetch(env.ERROR_INGEST_URL, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        message: err.message,
        stack: err.stack,
        context,
        at: new Date().toISOString(),
      }),
      signal: AbortSignal.timeout(2_000),
    });
  } catch (sendError) {
    console.error("Could not report an error", sendError, err);
  }
}
