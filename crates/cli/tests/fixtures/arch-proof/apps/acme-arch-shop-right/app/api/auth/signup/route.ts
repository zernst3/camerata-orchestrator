import { NextResponse, after } from "next/server";
import { z } from "zod";
import { createClient } from "@/lib/supabase/server";
import { supabaseAdmin } from "@/lib/supabase/admin";
import { reportError } from "@/lib/report-error";
import { track } from "@/lib/analytics";
import { checkRateLimit } from "@/lib/rate-limit";

const SignupSchema = z.object({
  email: z.string().email(),
  password: z.string().min(8),
  displayName: z.string().trim().min(1).max(80),
});

export async function POST(request: Request) {
  const ip = request.headers.get("x-forwarded-for")?.split(",")[0]?.trim() ?? "unknown";
  if (!(await checkRateLimit(`signup:${ip}`))) {
    return NextResponse.json({ error: "Too many attempts, please wait a minute" }, { status: 429 });
  }

  const parsed = SignupSchema.safeParse(await request.json());
  if (!parsed.success) {
    return NextResponse.json({ error: "Please check the form and try again" }, { status: 400 });
  }
  const { email, password, displayName } = parsed.data;

  const supabase = await createClient();
  const { data, error } = await supabase.auth.signUp({
    email,
    password,
    options: { data: { display_name: displayName } },
  });
  if (error || !data.user) {
    return NextResponse.json({ error: "Sign up failed" }, { status: 400 });
  }
  const userId = data.user.id;
  // Supabase answers an address that already has an account with a user that has no identities.
  // The answer is the same, so nobody learns which addresses have an account.
  if (data.user.identities?.length === 0) {
    return NextResponse.json({ userId }, { status: 201 });
  }

  // The welcome email goes on the outbox, which the outbox job sends and tries again; the
  // answer does not wait for the mail service.
  const { error: queueError } = await supabaseAdmin
    .from("outbox")
    .insert({ kind: "welcome", payload: { email, display_name: displayName } });
  if (queueError) {
    await reportError(queueError, { step: "queue the welcome email" });
  }

  // The analytics event is best effort and runs after the answer is sent.
  after(async () => {
    try {
      await track("signed_up", { userId });
    } catch (err) {
      console.warn("Analytics event failed", err);
    }
  });

  return NextResponse.json({ userId }, { status: 201 });
}
