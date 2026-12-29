import { createClient } from "@supabase/supabase-js";

export const supabase = createClient(
  import.meta.env.VITE_SUPABASE_URL,
  import.meta.env.VITE_SUPABASE_PUBLISHABLE_KEY,
);

const PICTURE_BYTES = 5 * 1024 * 1024;

export type Lesson = { id: number; title: string; sheet_path: string };

/** The table of contents on the front page, which visitors see before they buy the course. */
export async function lessonTitles(): Promise<string[]> {
  const { data, error } = await supabase.rpc("lesson_titles");
  if (error) throw new Error("The contents could not be loaded.", { cause: error });
  return data;
}

export async function lessons(): Promise<Lesson[]> {
  const { data, error } = await supabase
    .from("lessons")
    .select("id, title, sheet_path")
    .order("id")
    .limit(60);
  if (error) throw new Error("The lessons could not be loaded.", { cause: error });
  return data;
}

/** The sheet with the drawings and measures of one lesson. */
export async function openSheet(lesson: Lesson): Promise<Blob> {
  const { data, error } = await supabase.storage.from("lesson-sheets").download(lesson.sheet_path);
  if (error) throw new Error("The sheet could not be opened.", { cause: error });
  return data;
}

/** Which sheets are there already. The teacher adds them one by one while the course runs. */
export async function sheetsSoFar(): Promise<string[]> {
  const { data, error } = await supabase.storage.from("lesson-sheets").list("", { limit: 200 });
  if (error) throw new Error("The sheets could not be listed.", { cause: error });
  return data.map((file) => file.name);
}

/** A photo of the own work, which only its maker and the teacher look at. */
export async function handIn(makerId: string, lesson: Lesson, photo: File): Promise<void> {
  if (photo.type !== "image/jpeg" || photo.size > PICTURE_BYTES) {
    throw new Error("Please choose a JPEG of up to 5 MB.");
  }
  const { error } = await supabase.storage
    .from("own-work")
    .upload(`${makerId}/${lesson.id}-${crypto.randomUUID()}.jpg`, photo, {
      contentType: photo.type,
    });
  if (error) throw new Error("The photo could not be handed in.", { cause: error });
}
