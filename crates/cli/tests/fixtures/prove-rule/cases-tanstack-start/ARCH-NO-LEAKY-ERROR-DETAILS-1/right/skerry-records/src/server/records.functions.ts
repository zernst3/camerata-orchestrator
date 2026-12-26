import { createServerFn } from "@tanstack/react-start";
import { z } from "zod";

import { sellerOnly, ShopNotice } from "./seller";

const PAGE = 25;

/** The records a seller has in the shop. */
export const myRecords = createServerFn({ method: "GET" })
  .middleware([sellerOnly])
  .validator(z.object({ page: z.number().int().min(1).max(400) }))
  .handler(async ({ data, context }) => {
    const from = (data.page - 1) * PAGE;
    const { data: records, error } = await context.supabase
      .from("records")
      .select("id, artist, title, grade, price_cents, sold_at")
      .eq("seller_id", context.sellerId)
      .order("listed_at", { ascending: false })
      .range(from, from + PAGE - 1);
    if (error) {
      console.error("records not read", error.code);
      throw new ShopNotice("Your records could not be loaded. Please try again.");
    }
    return records;
  });

const shelfName = z.object({ name: z.string().trim().min(2).max(40) });

/** Every seller has one shelf, and its name is in the address of its page. */
export const nameShelf = createServerFn({ method: "POST" })
  .middleware([sellerOnly])
  .validator(shelfName)
  .handler(async ({ data, context }) => {
    try {
      const { error } = await context.supabase
        .from("shelves")
        .upsert({ seller_id: context.sellerId, name: data.name }, { onConflict: "seller_id" });
      if (error?.code === "23505") throw new ShopNotice(`The name ${data.name} is taken already.`);
      if (error) throw error;
      return { name: data.name, problem: null };
    } catch (error) {
      if (error instanceof ShopNotice) return { name: null, problem: error.message };
      console.error("shelf not named", (error as { code?: string }).code ?? "no code");
      return { name: null, problem: "The name could not be saved. Please try again." };
    }
  });

const newRecord = z.object({
  artist: z.string().trim().min(1).max(120),
  title: z.string().trim().min(1).max(160),
  grade: z.enum(["mint", "very good", "good", "fair"]),
  priceCents: z.number().int().min(100).max(500_000),
  pressing: z.string().trim().max(40),
});

/** Puts a record on the seller's shelf. */
export const listRecord = createServerFn({ method: "POST" })
  .middleware([sellerOnly])
  .validator(newRecord)
  .handler(async ({ data, context }) => {
    const { data: record, error } = await context.supabase
      .from("records")
      .insert({
        seller_id: context.sellerId,
        artist: data.artist,
        title: data.title,
        grade: data.grade,
        price_cents: data.priceCents,
        pressing: data.pressing,
      })
      .select("id")
      .single();
    if (error) {
      console.error("record not listed", error.code);
      throw new ShopNotice("The record could not be listed. Please try again.");
    }
    return { id: record.id as string };
  });
