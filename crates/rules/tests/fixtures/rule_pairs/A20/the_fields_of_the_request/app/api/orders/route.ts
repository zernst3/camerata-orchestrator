import { z } from "zod";
import { saveOrder } from "@/lib/orders";

const Order = z.object({
  title: z.string().min(1, "Write a title").max(200, "Use 200 characters or fewer"),
  amount: z.number("Write a number").int("Use whole units").positive("Use a number above 0"),
});

export async function POST(request: Request) {
  const parsed = Order.safeParse(await request.json().catch(() => null));
  if (!parsed.success) {
    return Response.json(
      { error: { code: "INVALID_INPUT", message: "Check the fields", details: parsed.error.flatten() } },
      { status: 422 },
    );
  }
  return Response.json({ id: await saveOrder(parsed.data) }, { status: 201 });
}
