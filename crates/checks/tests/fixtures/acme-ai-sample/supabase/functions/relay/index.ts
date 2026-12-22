// The Acme relay: a made-up Supabase edge function (acme-ai-sample, #723). It hands a model API
// URL to a helper from another file, which the call map does not follow, so the map lists the
// call with what it could not read.
import { postJson } from "../_shared/post-json.ts";

const MODEL_API = "https://api.mistral.ai/v1";

Deno.serve(async (req) => {
  const body = await req.json();
  await fetch("/api/relay-log", { method: "POST" }); // planted: no-entry-twin-of-edge-function-provider-url-unread-request
  return postJson(`${MODEL_API}/chat/completions`, body); // planted: edge-function-provider-url-unread-request
});
