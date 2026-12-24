import { z } from "zod";
import type { Request, Response } from "express";

const Transfer = z.object({ accountId: z.string().uuid(), amountCents: z.number().int().positive() });

export class Account {
  constructor(readonly id: string, private balanceCents: number) {}

  withdraw(amountCents: number): void {
    if (amountCents > this.balanceCents) throw new Error("insufficient funds");
    this.balanceCents -= amountCents;
  }
}

export function transferHandler(service: { transfer(t: z.infer<typeof Transfer>): Promise<void> }) {
  return async (req: Request, res: Response) => {
    const parsed = Transfer.safeParse(req.body);
    if (!parsed.success) {
      return res.status(422).json({ error: { code: "INVALID_TRANSFER", message: "Check the fields." } });
    }
    await service.transfer(parsed.data);
    return res.status(204).end();
  };
}
