import { z } from "zod";
import { loadSettings } from "@/lib/settings";

const Settings = z.object({ mailServer: z.string(), mailLogin: z.string() });

export async function POST() {
  const parsed = Settings.safeParse(await loadSettings());
  if (!parsed.success) {
    return Response.json(
      { error: { code: "INTERNAL", message: "Something went wrong", details: parsed.error.flatten() } },
      { status: 500 },
    );
  }
  return Response.json({ ready: true });
}
