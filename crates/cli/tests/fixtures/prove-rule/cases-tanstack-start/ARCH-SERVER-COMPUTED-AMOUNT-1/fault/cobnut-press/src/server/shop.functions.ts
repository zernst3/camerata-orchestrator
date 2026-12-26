import { createServerFn } from "@tanstack/react-start";
import { z } from "zod";

import { openPayment, query } from "./shop.server";

export type Print = { id: string; title: string; artist: string; price_pence: number; in_stock: number };

/** The prints on the front page, the newest first. */
export const newPrints = createServerFn({ method: "GET" }).handler(async () => {
  return query<Print>(
    `SELECT id, title, artist, price_pence, in_stock FROM prints
      WHERE published ORDER BY added_on DESC, id LIMIT 24`,
  );
});

const basket = z.object({
  lines: z
    .array(
      z.object({
        printId: z.uuid(),
        quantity: z.number().int().min(1).max(10),
        pricePence: z.number().int().min(100).max(200_000),
      }),
    )
    .min(1)
    .max(20),
});

/** Turns the basket into a payment page, when every print is still there. */
export const checkOut = createServerFn({ method: "POST" })
  .validator(basket)
  .handler(async ({ data }) => {
    const prints = await query<{ id: string; title: string; in_stock: number }>(
      "SELECT id, title, in_stock FROM prints WHERE published AND id = ANY($1::uuid[])",
      [data.lines.map((line) => line.printId)],
    );
    const items = data.lines.map((line) => {
      const print = prints.find((one) => one.id === line.printId);
      if (!print || print.in_stock < line.quantity) {
        throw new Error("A print in your basket is sold out. Please look at your basket again.");
      }
      return {
        quantity: line.quantity,
        price_data: {
          currency: "gbp",
          unit_amount: line.pricePence,
          product_data: { name: print.title, metadata: { printId: print.id } },
        },
      };
    });
    return openPayment({ items, purpose: "order" });
  });

/** Supporters choose themselves what they give to the workshop for young printers. */
export const giveToWorkshop = createServerFn({ method: "POST" })
  .validator(z.object({ pence: z.number().int().min(200).max(100_000) }))
  .handler(async ({ data }) => {
    const gift = {
      quantity: 1,
      price_data: {
        currency: "gbp",
        unit_amount: data.pence,
        product_data: { name: "Gift to the young printers' workshop" },
      },
    };
    return openPayment({ items: [gift], purpose: "gift" });
  });
