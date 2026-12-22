import { supabase } from "./supabase-browser";

export async function uploadPicture(userId: string, file: File) {
  const path = `${userId}/${crypto.randomUUID()}.png`;
  const { error } = await supabase.storage.from("pictures").upload(path, file);
  return error ? null : path;
}
