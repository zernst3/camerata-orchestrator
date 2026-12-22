import { z } from "zod";

export const newOrder = z.object({ currency: z.enum(["EUR", "GBP"]) });
