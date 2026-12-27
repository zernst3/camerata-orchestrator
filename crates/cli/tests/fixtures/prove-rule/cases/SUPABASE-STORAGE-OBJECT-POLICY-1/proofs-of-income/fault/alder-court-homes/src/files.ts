import { createClient } from "@supabase/supabase-js";

export const supabase = createClient(
  import.meta.env.VITE_SUPABASE_URL,
  import.meta.env.VITE_SUPABASE_PUBLISHABLE_KEY,
);

const OPEN_SECONDS = 300;
const ENDINGS: Record<string, string> = {
  "application/pdf": "pdf",
  "image/jpeg": "jpg",
};

export type RentCheck = { year: number; payslip_path: string; handed_in_at: string };
export type FolderEntry = { path: string; name: string };

async function openFor(bucket: string, path: string): Promise<string> {
  const { data, error } = await supabase.storage.from(bucket).createSignedUrl(path, OPEN_SECONDS);
  if (error) throw new Error("The file could not be opened.", { cause: error });
  return data.signedUrl;
}

/** Hands in the payslip of this year. The office works out the rent from it. */
export async function handInPayslip(tenantId: string, year: number, file: File): Promise<void> {
  const ending = ENDINGS[file.type];
  if (!ending) throw new Error("Please hand in a PDF or a photo.");
  const path = `${tenantId}/${year}-${crypto.randomUUID()}.${ending}`;
  const stored = await supabase.storage
    .from("payslips")
    .upload(path, file, { contentType: file.type });
  if (stored.error) {
    throw new Error("The payslip could not be handed in.", { cause: stored.error });
  }
  const { error } = await supabase.from("rent_checks").insert({ year, payslip_path: path });
  if (error) throw new Error("The rent check could not be started.", { cause: error });
}

export async function rentChecksOf(tenantId: string): Promise<RentCheck[]> {
  const { data, error } = await supabase
    .from("rent_checks")
    .select("year, payslip_path, handed_in_at")
    .eq("tenant_id", tenantId)
    .order("year", { ascending: false })
    .limit(10);
  if (error) throw new Error("The rent checks could not be loaded.", { cause: error });
  return data;
}

export function openPayslip(check: RentCheck): Promise<string> {
  return openFor("payslips", check.payslip_path);
}

/** Puts a file into the tenant's own folder. Tenants keep there what they like. */
export async function addToFolder(tenantId: string, file: File): Promise<void> {
  const name = file.name.replace(/[^\w.-]+/g, "_").slice(-100);
  const { error } = await supabase.storage
    .from("tenant-folders")
    .upload(`${tenantId}/${crypto.randomUUID()}/${name}`, file, { contentType: file.type });
  if (error) throw new Error("The file could not be added.", { cause: error });
}

export async function folderOf(tenantId: string): Promise<FolderEntry[]> {
  const files = supabase.storage.from("tenant-folders");
  const { data: places, error } = await files.list(tenantId, { limit: 100 });
  if (error) throw new Error("The folder could not be opened.", { cause: error });
  const found = await Promise.all(
    places.map(async (place) => {
      const inside = await files.list(`${tenantId}/${place.name}`, { limit: 1 });
      if (inside.error) throw new Error("The folder could not be opened.", { cause: inside.error });
      return inside.data.map((file) => ({
        path: `${tenantId}/${place.name}/${file.name}`,
        name: file.name,
      }));
    }),
  );
  return found.flat();
}

export function openFromFolder(entry: FolderEntry): Promise<string> {
  return openFor("tenant-folders", entry.path);
}

export async function removeFromFolder(entry: FolderEntry): Promise<void> {
  const { error } = await supabase.storage.from("tenant-folders").remove([entry.path]);
  if (error) throw new Error("The file could not be removed.", { cause: error });
}

export async function openNotice(path: string): Promise<string> {
  return openFor("house-notices", path);
}
