import { NextResponse, after } from "next/server";
import { z } from "zod";
import { sendEmail } from "@/lib/email";
import { questionEmail } from "@/lib/email-templates";
import { reportError } from "@/lib/report-error";

const HELP_DESK = "help@acme-shop.example";

const QuestionSchema = z.object({
  email: z.string().email(),
  question: z.string().trim().min(1).max(2_000),
});

export async function POST(request: Request) {
  const parsed = QuestionSchema.safeParse(await request.json());
  if (!parsed.success) {
    return NextResponse.json({ error: "Please check the form and try again" }, { status: 400 });
  }
  const { email, question } = parsed.data;

  after(async () => {
    try {
      await sendEmail(questionEmail(HELP_DESK, email, question));
    } catch (err) {
      await reportError(err, { step: "send a question to the help desk" });
    }
  });
  return NextResponse.json({ sent: true }, { status: 202 });
}
