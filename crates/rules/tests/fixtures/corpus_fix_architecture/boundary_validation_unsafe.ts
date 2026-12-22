import type { Request, Response } from "express";

type Transfer = { accountId: string; amountCents: number };

export function transferHandler(service: { transfer(t: Transfer): Promise<void> }) {
  return async (req: Request, res: Response) => {
    const { accountId, amountCents } = req.body as Transfer;
    await service.transfer({ accountId, amountCents });
    return res.status(204).end();
  };
}
