import { createClient } from "@supabase/supabase-js";
const sb = createClient(u, k);
const ch = sb.channel("room");
ch.on("broadcast", { event: "note" }, ({ payload, meta }) => show(payload.text, payload.id, meta?.id)).subscribe();
