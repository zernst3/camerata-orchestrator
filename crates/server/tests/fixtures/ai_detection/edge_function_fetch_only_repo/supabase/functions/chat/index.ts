// Made-up edge function for AI detection tests: no SDK, a plain fetch to a model API host.
Deno.serve(async (req: Request) => {
  const body = await req.text();
  const upstream = await fetch("https://api.openai.com/v1/chat/completions", {
    method: "POST",
    headers: { "content-type": "application/json" },
    body,
  });
  return new Response(upstream.body, { status: upstream.status });
});
