// The Acme member ask function: the twin of ask-anyone (acme-ai-sample, #726). It verifies the
// caller's session token with Supabase Auth before the model call and refuses anyone else.
import OpenAI from "npm:openai@4";
import { createClient } from "npm:@supabase/supabase-js@2";

const client = new OpenAI({ apiKey: Deno.env.get("ACME_MODEL_KEY") });

Deno.serve(async (req) => { // planted: caller-check-verified-user-twin
  const token = (req.headers.get("Authorization") ?? "").replace("Bearer ", "");
  const supabase = createClient(
    Deno.env.get("SUPABASE_URL")!,
    Deno.env.get("SUPABASE_ANON_KEY")!,
  );
  const { data, error } = await supabase.auth.getUser(token);
  if (error || !data.user) {
    return new Response("Unauthorized", { status: 401 });
  }
  const { prompt } = await req.json();
  const reply = await client.chat.completions.create({
    model: "acme-chat-small-3",
    messages: [{ role: "user", content: prompt }],
  });
  return Response.json(reply);
});
