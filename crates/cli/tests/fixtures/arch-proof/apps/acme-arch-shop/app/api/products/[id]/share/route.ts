import { NextResponse, after } from "next/server";
import { z } from "zod";
import { sendEmail } from "@/lib/email";

const ShareSchema = z.object({
  to: z.string().email(),
  subject: z.string().min(1).max(150),
  html: z.string().min(1).max(20_000),
});

export async function POST(request: Request) {
  const parsed = ShareSchema.safeParse(await request.json());
  if (!parsed.success) {
    return NextResponse.json({ error: "Please enter a valid email" }, { status: 400 });
  }
  const { to, subject, html } = parsed.data;

  after(async () => {
    try {
      await sendEmail({ to, subject, html });
    } catch (err) {
      console.error("A shared product was not sent", err);
    }
  });
  return NextResponse.json({ shared: true }, { status: 202 });
}
