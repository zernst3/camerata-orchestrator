import { createClient } from "@supabase/supabase-js";
const sb = createClient(u, k);
const ch = sb.channel("room");
const tell = (event: string, payload: any) => ch.send({ type: "broadcast", event, payload });
tell("note", { text: 1 });
