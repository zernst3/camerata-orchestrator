import { createClient } from "@supabase/supabase-js";

export const supabase = createClient(
  import.meta.env.VITE_SUPABASE_URL,
  import.meta.env.VITE_SUPABASE_PUBLISHABLE_KEY,
);

const OPEN_SECONDS = 300;
const PLAN_BYTES = 3 * 1024 * 1024;

export type Plot = { id: number; sunny: boolean; free_from: string | null };

/** The page with the plots that become free, for everybody who looks for one. */
export async function freePlots(): Promise<Plot[]> {
  const { data, error } = await supabase
    .from("plots")
    .select("id, sunny, free_from")
    .not("free_from", "is", null)
    .order("free_from")
    .limit(40);
  if (error) throw new Error("The plots could not be loaded.", { cause: error });
  return data;
}

/** The garden's own map with paths and taps, shown on the front page. */
export function gardenMap(): string {
  return supabase.storage.from("garden-maps").getPublicUrl("map.png").data.publicUrl;
}

/** A drawing of the beds: gardeners keep one for each year to plan what grows where. */
export async function keepBedPlan(gardenerId: string, year: number, drawing: File): Promise<void> {
  if (drawing.type !== "image/png" || drawing.size > PLAN_BYTES) {
    throw new Error("Please choose a PNG of up to 3 MB.");
  }
  const { error } = await supabase.storage
    .from("bed-plans")
    .upload(`${gardenerId}/${year}-${crypto.randomUUID()}.png`, drawing, {
      contentType: drawing.type,
    });
  if (error) throw new Error("The drawing could not be kept.", { cause: error });
}

export async function bedPlansOf(gardenerId: string): Promise<string[]> {
  const files = supabase.storage.from("bed-plans");
  const { data, error } = await files.list(gardenerId, {
    limit: 30,
    sortBy: { column: "name", order: "desc" },
  });
  if (error) throw new Error("The drawings could not be loaded.", { cause: error });
  if (data.length === 0) return [];
  const links = await files.createSignedUrls(
    data.map((file) => `${gardenerId}/${file.name}`),
    OPEN_SECONDS,
  );
  if (links.error) throw new Error("The drawings could not be opened.", { cause: links.error });
  return links.data.flatMap((link) => (link.signedUrl ? [link.signedUrl] : []));
}
