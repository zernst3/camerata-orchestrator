import { createClient } from "@supabase/supabase-js";

const supabase = createClient(
  import.meta.env.VITE_SUPABASE_URL,
  import.meta.env.VITE_SUPABASE_PUBLISHABLE_KEY,
);

export type UploadTicket = { bucket: string; path: string; token: string };

const PHOTO_TYPES = ["image/jpeg", "image/png", "image/heic"];
const PHOTO_BYTES = 10 * 1024 * 1024;

/** What the form says below the picture field, or nothing when the picture is fine. */
export function photoProblem(photo: File): string | undefined {
  if (!PHOTO_TYPES.includes(photo.type)) return "Please choose a JPEG, PNG or HEIC picture.";
  if (photo.size > PHOTO_BYTES) return "Please choose a picture of at most 10 MB.";
  return undefined;
}

/** Sends each file to its ticket and answers the names of the files that did not arrive. */
export async function sendFiles(tickets: UploadTicket[], files: File[]): Promise<string[]> {
  const sent = await Promise.all(
    tickets.map(async (ticket, n) => {
      const file = files[n];
      if (!file) return undefined;
      const { error } = await supabase.storage
        .from(ticket.bucket)
        .uploadToSignedUrl(ticket.path, ticket.token, file, { contentType: file.type });
      return error ? file.name : undefined;
    }),
  );
  return sent.filter((name) => name !== undefined);
}
