import { createClient } from "@supabase/supabase-js";

export const supabase = createClient(
  import.meta.env.VITE_SUPABASE_URL,
  import.meta.env.VITE_SUPABASE_PUBLISHABLE_KEY,
);

const LISTEN_SECONDS = 3600;
const ENDINGS: Record<string, string> = {
  "audio/webm": "webm",
  "audio/mp4": "m4a",
  "audio/mpeg": "mp3",
};

export type Recording = { id: string; piece: string; path: string; recorded_at: string };

function endingOf(type: string): string {
  const ending = ENDINGS[type.split(";")[0] ?? ""];
  if (!ending) throw new Error("This kind of recording can't be stored.");
  return ending;
}

/** Stores what a pupil has just played and lists it for the teacher. */
export async function addRecording(pupilId: string, piece: string, sound: Blob): Promise<void> {
  const contentType = sound.type.split(";")[0] ?? "";
  const path = `${pupilId}/${crypto.randomUUID()}.${endingOf(sound.type)}`;
  const files = supabase.storage.from("recordings");
  const stored = await files.upload(path, sound, { contentType });
  if (stored.error) {
    throw new Error("The recording could not be stored.", { cause: stored.error });
  }
  const { error } = await supabase.from("recordings").insert({ piece, path });
  if (error) {
    await files.remove([path]);
    throw new Error("The recording could not be listed.", { cause: error });
  }
}

/** The last recordings of a pupil, for the pupil's own page and for the teacher's. */
export async function recordingsOf(pupilId: string): Promise<Recording[]> {
  const { data, error } = await supabase
    .from("recordings")
    .select("id, piece, path, recorded_at")
    .eq("pupil_id", pupilId)
    .order("recorded_at", { ascending: false })
    .limit(50);
  if (error) throw new Error("The recordings could not be loaded.", { cause: error });
  return data;
}

export async function listenTo(recording: Recording): Promise<string> {
  const { data, error } = await supabase.storage
    .from("recordings")
    .createSignedUrl(recording.path, LISTEN_SECONDS);
  if (error) throw new Error("The recording could not be opened.", { cause: error });
  return data.signedUrl;
}

export async function removeRecording(recording: Recording): Promise<void> {
  const removed = await supabase.storage.from("recordings").remove([recording.path]);
  if (removed.error) {
    throw new Error("The recording could not be removed.", { cause: removed.error });
  }
  const { error } = await supabase.from("recordings").delete().eq("id", recording.id);
  if (error) throw new Error("The recording could not be removed.", { cause: error });
}

/** The form "Play for us" on the website, for people who have no account yet. */
export async function sendAudition(sound: File): Promise<string> {
  const number = crypto.randomUUID();
  const { error } = await supabase.storage
    .from("auditions")
    .upload(`${number}.${endingOf(sound.type)}`, sound, { contentType: sound.type });
  if (error) throw new Error("The audition could not be sent.", { cause: error });
  return number;
}

export async function sheetMusic(path: string): Promise<Blob> {
  const { data, error } = await supabase.storage.from("sheet-music").download(path);
  if (error) throw new Error("The sheet could not be opened.", { cause: error });
  return data;
}
