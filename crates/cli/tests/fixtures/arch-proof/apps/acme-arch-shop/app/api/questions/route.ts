import { NextResponse, after } from "next/server";
import { z } from "zod";
import { sendEmail } from "@/lib/email";

const LetterSchema = z.object({
  to: z.string().email(),
  subject: z.string().max(200),
  text: z.string().trim().min(1).max(2_000),
});

export async function POST(request: Request) {
  const parsed = LetterSchema.safeParse(await request.json());
  if (!parsed.success) {
    return NextResponse.json({ error: "Please check the form and try again" }, { status: 400 });
  }
  const { to, subject, text } = parsed.data;

  after(async () => {
    try {
      await sendEmail({ to, subject, html: `<pre>${text.replace(/&/g, "&amp;").replace(/</g, "&lt;")}</pre>` });
    } catch (err) {
      console.error("A question was not sent", err);
    }
  });
  return NextResponse.json({ sent: true }, { status: 202 });
}
