import { NextResponse } from "next/server";
import { z } from "zod";
import { createClient } from "@/lib/supabase/server";
import { sendEmail } from "@/lib/email";
import { welcomeEmail } from "@/lib/email-templates";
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

  if (data.user.identities?.length === 0) {
    return NextResponse.json({ userId: data.user.id }, { status: 201 });
  }

  await sendEmail(welcomeEmail(email, displayName));
  await track("signed_up", { userId: data.user.id });

  return NextResponse.json({ userId: data.user.id }, { status: 201 });
}
