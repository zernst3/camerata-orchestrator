import { createClient } from "@supabase/supabase-js";

const supabase = createClient(process.env.SUPABASE_URL!, process.env.SUPABASE_SECRET_KEY!);

// Run once, when the project is set up.
export async function createAvatarBucket() {
  await supabase.storage.createBucket("avatars", {
    public: false,
  });
}

export function mayUpload(file: File): boolean {
  return file.size < 10_000_000 && file.type.startsWith("image/");
}
