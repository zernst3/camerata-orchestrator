import { z } from "zod";

// Read once at the start: the desk does not come up without its token and its badges.
export const settings = z
  .object({
    DESK_TOKEN: z.string().min(32),
    // The badge numbers and the names behind them, as JSON.
    BADGES: z.string().transform((text) => z.record(z.string()).parse(JSON.parse(text))),
    PRINTER_URL: z.string().url(),
  })
  .parse(process.env);
