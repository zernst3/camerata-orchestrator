import { NextResponse, after } from "next/server";
import { z } from "zod";
import { getProduct } from "@/lib/catalog";
import { sendEmail } from "@/lib/email";
import { sharedProductEmail } from "@/lib/email-templates";
import { reportError } from "@/lib/report-error";

const ShareSchema = z.object({ to: z.string().email() });

export async function POST(request: Request, { params }: { params: Promise<{ id: string }> }) {
  const parsed = ShareSchema.safeParse(await request.json());
  if (!parsed.success) {
    return NextResponse.json({ error: "Please enter a valid email" }, { status: 400 });
  }
  const product = await getProduct((await params).id);
  if (!product) {
    return NextResponse.json({ error: "No such product" }, { status: 404 });
  }

  after(async () => {
    try {
      await sendEmail(sharedProductEmail(parsed.data.to, product.name));
    } catch (err) {
      await reportError(err, { step: "send a shared product" });
    }
  });
  return NextResponse.json({ shared: true }, { status: 202 });
}
