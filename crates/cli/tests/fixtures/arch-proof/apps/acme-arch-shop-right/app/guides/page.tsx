import Link from "next/link";
import { supabaseAdmin } from "@/lib/supabase/admin";

export const metadata = { title: "Buying guides" };
export const revalidate = 3600;

export default async function GuidesPage() {
  const { data: guides, error } = await supabaseAdmin
    .from("guides")
    .select("id, slug, title")
    .order("created_at", { ascending: false })
    .limit(30);
  if (error) throw error;

  return (
    <section>
      <h1>Buying guides</h1>
      <ul>
        {guides.map((guide) => (
          <li key={guide.id}>
            <Link href={`/guides/${guide.slug}`}>{guide.title}</Link>
          </li>
        ))}
      </ul>
    </section>
  );
}
