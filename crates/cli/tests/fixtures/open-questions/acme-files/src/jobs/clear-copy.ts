import { inngest } from "../client";
import { storage } from "../storage";

export const clearCopy = inngest.createFunction(
  { id: "clear-copy" },
  { event: "file/replaced" },
  async ({ event }) => {
    await storage.remove(event.data.path);
  },
);
