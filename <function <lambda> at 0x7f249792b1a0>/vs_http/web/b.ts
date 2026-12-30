import { createClient } from "@supabase/supabase-js";
const sb = createClient(u, k);
const ch = sb.channel("room");
ch.httpSend("note", { text: 1 });
