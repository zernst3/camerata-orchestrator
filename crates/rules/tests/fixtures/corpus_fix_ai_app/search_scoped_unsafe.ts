// supabase/migrations/0004_sections.sql
create table sections (
  id bigint primary key generated always as identity,
  org_id uuid not null,
  content text not null,
  embedding extensions.vector(1536)
);
alter table sections enable row level security;
create function match_sections(query_embedding extensions.vector(1536), match_count int)
returns setof sections language sql stable set search_path = '' as $$
  select * from public.sections
  order by embedding operator(extensions.<=>) query_embedding limit match_count
$$;

// app/api/ask/route.ts
export async function findPassages(req: Request, vector: number[]) {
  await requireSession(req);
  const { data, error } = await supabaseAdmin.rpc("match_sections", {
    query_embedding: vector,
    match_count: 8,
  });
  if (error) throw error;
  return data.map((section) => section.content);
}
