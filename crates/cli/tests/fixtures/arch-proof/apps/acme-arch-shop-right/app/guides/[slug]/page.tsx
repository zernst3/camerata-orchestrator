import { notFound } from "next/navigation";
import { supabaseAdmin } from "@/lib/supabase/admin";

export const revalidate = 3600;

export default async function GuidePage({ params }: { params: Promise<{ slug: string }> }) {
  const { slug } = await params;
  const { data: guide, error } = await supabaseAdmin
    .from("guides")
    .select("title, body")
    .eq("slug", slug)
    .maybeSingle();
  if (error) throw error;
  if (!guide) {
    notFound();
  }

  return (
    <article>
      <h1>{guide.title}</h1>
      {guide.body.split("\n\n").map((paragraph: string, position: number) => (
        <p key={position}>{paragraph}</p>
      ))}
    </article>
  );
}
