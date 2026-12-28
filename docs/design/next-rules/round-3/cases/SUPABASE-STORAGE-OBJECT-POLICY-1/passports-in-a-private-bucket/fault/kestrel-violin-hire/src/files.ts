import { createClient } from "@supabase/supabase-js";

export const supabase = createClient(
  import.meta.env.VITE_SUPABASE_URL,
  import.meta.env.VITE_SUPABASE_PUBLISHABLE_KEY,
);

const OPEN_SECONDS = 120;
const PICTURES: Record<string, string> = { "image/jpeg": "jpg", "image/png": "png" };

export type Hire = { id: string; violin: string; starts_on: string; identity_path: string | null };

function endingOf(file: File): string {
  const ending = PICTURES[file.type];
  if (!ending) throw new Error("Please choose a photo.");
  return ending;
}

async function openFor(bucket: string, path: string): Promise<string> {
  const { data, error } = await supabase.storage.from(bucket).createSignedUrl(path, OPEN_SECONDS);
  if (error) throw new Error("The file could not be opened.", { cause: error });
  return data.signedUrl;
}

/** Before the first hire the shop wants to see an identity card or a passport. */
export async function sendIdentityCard(hirerId: string, hireId: string, file: File): Promise<void> {
  const path = `${hirerId}/${hireId}.${endingOf(file)}`;
  const stored = await supabase.storage
    .from("identity-cards")
    .upload(path, file, { contentType: file.type });
  if (stored.error) throw new Error("The photo could not be sent.", { cause: stored.error });
  const { error } = await supabase.from("hires").update({ identity_path: path }).eq("id", hireId);
  if (error) throw new Error("The hire could not be updated.", { cause: error });
}

export async function openIdentityCard(hire: Hire): Promise<string> {
  if (!hire.identity_path) throw new Error("Nothing was sent for this hire yet.");
  return openFor("identity-cards", hire.identity_path);
}

export async function hiresOf(hirerId: string): Promise<Hire[]> {
  const { data, error } = await supabase
    .from("hires")
    .select("id, violin, starts_on, identity_path")
    .eq("hirer_id", hirerId)
    .order("starts_on", { ascending: false })
    .limit(20);
  if (error) throw new Error("The hires could not be loaded.", { cause: error });
  return data;
}

/** Scratches and dents that the violin has when it is handed over. */
export async function addConditionPhoto(hirerId: string, hireId: string, file: File): Promise<void> {
  const path = `${hirerId}/${hireId}/${crypto.randomUUID()}.${endingOf(file)}`;
  const { error } = await supabase.storage
    .from("condition-photos")
    .upload(path, file, { contentType: file.type });
  if (error) throw new Error("The photo could not be added.", { cause: error });
}

export async function conditionPhotos(hirerId: string, hireId: string): Promise<string[]> {
  const folder = `${hirerId}/${hireId}`;
  const files = supabase.storage.from("condition-photos");
  const { data: photos, error } = await files.list(folder, { limit: 30 });
  if (error) throw new Error("The photos could not be loaded.", { cause: error });
  if (photos.length === 0) return [];
  const links = await files.createSignedUrls(
    photos.map((photo) => `${folder}/${photo.name}`),
    OPEN_SECONDS,
  );
  if (links.error) throw new Error("The photos could not be opened.", { cause: links.error });
  return links.data.flatMap((link) => (link.signedUrl ? [link.signedUrl] : []));
}

export function openCareGuide(path: string): Promise<string> {
  return openFor("care-guides", path);
}
