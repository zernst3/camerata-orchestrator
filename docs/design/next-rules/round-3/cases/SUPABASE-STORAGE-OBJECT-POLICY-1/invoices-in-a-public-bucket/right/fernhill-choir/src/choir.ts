import { createClient } from "@supabase/supabase-js";

export const supabase = createClient(
  import.meta.env.VITE_SUPABASE_URL,
  import.meta.env.VITE_SUPABASE_PUBLISHABLE_KEY,
);

const OPEN_SECONDS = 180;
const PORTRAIT_BYTES = 2 * 1024 * 1024;

export type Invoice = { term: string; cents: number; file_path: string; paid_on: string | null };
export type Singer = { id: string; stage_name: string; voice: string; portrait_path: string | null };

async function openFor(bucket: string, path: string): Promise<string> {
  const { data, error } = await supabase.storage.from(bucket).createSignedUrl(path, OPEN_SECONDS);
  if (error) throw new Error("The file could not be opened.", { cause: error });
  return data.signedUrl;
}

/** The page "Who sings here", which every visitor of the site sees. */
export async function singers(): Promise<(Singer & { portrait: string | null })[]> {
  const { data, error } = await supabase
    .from("singers")
    .select("id, stage_name, voice, portrait_path")
    .order("stage_name")
    .limit(120);
  if (error) throw new Error("The singers could not be loaded.", { cause: error });
  const portraits = supabase.storage.from("portraits");
  return data.map((singer) => ({
    ...singer,
    portrait: singer.portrait_path
      ? portraits.getPublicUrl(singer.portrait_path).data.publicUrl
      : null,
  }));
}

export async function changePortrait(singerId: string, picture: File): Promise<void> {
  if (picture.type !== "image/jpeg" || picture.size > PORTRAIT_BYTES) {
    throw new Error("Please choose a JPEG of up to 2 MB.");
  }
  const path = `${singerId}/${crypto.randomUUID()}.jpg`;
  const stored = await supabase.storage
    .from("portraits")
    .upload(path, picture, { contentType: picture.type });
  if (stored.error) throw new Error("The picture could not be stored.", { cause: stored.error });
  const { error } = await supabase
    .from("singers")
    .update({ portrait_path: path })
    .eq("id", singerId);
  if (error) throw new Error("The picture could not be shown.", { cause: error });
}

export async function invoicesOf(singerId: string): Promise<Invoice[]> {
  const { data, error } = await supabase
    .from("fee_invoices")
    .select("term, cents, file_path, paid_on")
    .eq("singer_id", singerId)
    .order("term", { ascending: false })
    .limit(12);
  if (error) throw new Error("The invoices could not be loaded.", { cause: error });
  return data;
}

export function openInvoice(invoice: Invoice): Promise<string> {
  return openFor("fee-invoices", invoice.file_path);
}

/** A singer's own scan of a printed score, with breaths and entries marked in pencil. */
export async function keepScore(singerId: string, piece: string, scan: File): Promise<void> {
  const name = piece.replace(/[^\w-]+/g, "_").slice(0, 80);
  const { error } = await supabase.storage
    .from("marked-scores")
    .upload(`${singerId}/${name}.pdf`, scan, { contentType: "application/pdf" });
  if (error) throw new Error("The score could not be kept.", { cause: error });
}

export async function scoresOf(singerId: string): Promise<string[]> {
  const { data, error } = await supabase.storage
    .from("marked-scores")
    .list(singerId, { limit: 100, sortBy: { column: "name", order: "asc" } });
  if (error) throw new Error("The scores could not be loaded.", { cause: error });
  return data.map((file) => `${singerId}/${file.name}`);
}

export function openScore(path: string): Promise<string> {
  return openFor("marked-scores", path);
}
