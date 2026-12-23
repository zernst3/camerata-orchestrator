// app/api/preview/route.ts
const Body = z.object({ url: z.url() });

export async function POST(req: Request) {
  await requireSession();
  const { url } = Body.parse(await req.json());
  const res = await fetch(url, { signal: AbortSignal.timeout(5000) });
  if (!res.ok) return new Response("Not found", { status: 404 });
  return Response.json({ html: (await res.text()).slice(0, 2000) });
}
