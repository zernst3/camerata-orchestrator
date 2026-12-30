import { createClient } from "@supabase/supabase-js";
const sb = createClient(u, k);
const ch = sb.channel("room");
ch.on("broadcast", { event: "note" }, (m) => show(m.payload.text, m.event, m.type)).subscribe();
