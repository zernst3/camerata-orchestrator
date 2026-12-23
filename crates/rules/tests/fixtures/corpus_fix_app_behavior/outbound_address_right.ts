// app/api/repo/route.ts
export async function GET(req: Request) {
  await requireSession();
  const name = RepoName.parse(new URL(req.url).searchParams.get("name"));
  const res = await fetch(`https://api.github.com/repos/acme/${encodeURIComponent(name)}`, {
    signal: AbortSignal.timeout(5000),
  });
  if (!res.ok) return new Response("Not found", { status: 404 });
  return Response.json(RepoSummary.parse(await res.json()));
}
