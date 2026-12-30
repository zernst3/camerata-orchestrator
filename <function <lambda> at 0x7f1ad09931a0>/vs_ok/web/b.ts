import { createClient } from "@supabase/supabase-js";
const sb = createClient(u, k);
const ch = sb.channel("room");
ch.send({ type: "broadcast", event: "note", payload: { text: 1 } });
