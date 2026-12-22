// The Acme house gateway: a made-up Supabase edge function (acme-ai-sample, #723). It calls a
// service nobody's table knows, at an address that ends like a model API's.
Deno.serve(async (req) => {
  const body = await req.text();
  return fetch("https://models.acme.example/v1/chat/completions", { method: "POST", body }); // planted: unknown-model-service
});
