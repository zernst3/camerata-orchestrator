/** What the pages of Crumbtrail (the map, "My walks" and the page of a bakery) do with Supabase. */
import { createClient, type User } from "@supabase/supabase-js";
import { z } from "zod";

const supabase = createClient(
  import.meta.env.VITE_SUPABASE_URL,
  import.meta.env.VITE_SUPABASE_PUBLISHABLE_KEY,
);

/** Somebody who uses the app: a guest who only pressed "Plan a walk", or a person with an account. */
export type Walker = { id: string; isGuest: boolean };

function toWalker(user: User): Walker {
  return { id: user.id, isGuest: user.is_anonymous === true };
}

export async function currentWalker(): Promise<Walker | null> {
  const { data } = await supabase.auth.getSession();
  return data.session ? toWalker(data.session.user) : null;
}

/** "Plan a walk" works without a name or an address. The captcha keeps scripts away. */
export async function startAsGuest(captchaToken: string): Promise<Walker> {
  const { data, error } = await supabase.auth.signInAnonymously({ options: { captchaToken } });
  if (error || !data.user) throw error ?? new Error("No guest was made.");
  return toWalker(data.user);
}

/** Turns a guest into a person with an account. Their walks stay as they are. */
export async function openAccount(email: string): Promise<void> {
  const { error } = await supabase.auth.updateUser({ email });
  if (error) throw error;
}

/** The page after the link in the email: the new session says that this is no guest any more. */
export async function accountConfirmed(): Promise<Walker | null> {
  const { data, error } = await supabase.auth.refreshSession();
  if (error) throw error;
  return data.user ? toWalker(data.user) : null;
}

// Walks ------------------------------------------------------------------------------------------

export const walkForm = z.object({
  title: z.string().trim().min(1).max(80),
  walkOn: z.iso.date().nullable(),
  bakeries: z.array(z.uuid()).min(1).max(12),
});

export async function planWalk(walker: Walker, form: z.infer<typeof walkForm>): Promise<string> {
  const walk = walkForm.parse(form);
  const { data, error } = await supabase
    .from("walks")
    .insert({ walker_id: walker.id, title: walk.title, walk_on: walk.walkOn })
    .select("id")
    .single();
  if (error) throw error;
  const stops = walk.bakeries.map((bakery, n) => ({
    walk_id: data.id,
    place: n + 1,
    bakery_id: bakery,
  }));
  const { error: missing } = await supabase.from("stops").insert(stops);
  if (missing) {
    await supabase.from("walks").delete().eq("id", data.id);
    throw missing;
  }
  return data.id;
}

export async function myWalks() {
  const { data, error } = await supabase
    .from("walks")
    .select("id, title, walk_on, stops (place, bakery:bakeries (id, name, latitude, longitude))")
    .order("created_at", { ascending: false })
    .order("place", { referencedTable: "stops" })
    .limit(50);
  if (error) throw error;
  return data;
}

// Reviews ----------------------------------------------------------------------------------------

/** The sentence under the reviews. The form is only shown when there is none. */
export function whyNoForm(walker: Walker | null): string | null {
  if (!walker || walker.isGuest) return "Reviews are written by people with an account. Open one?";
  return null;
}

export const reviewForm = z.object({
  signedAs: z.string().trim().min(2).max(40),
  stars: z.number().int().min(1).max(5),
  body: z.string().trim().min(1).max(1500),
});

export async function writeReview(
  author: Walker,
  bakery: string,
  form: z.infer<typeof reviewForm>,
): Promise<"written" | "already there"> {
  const review = reviewForm.parse(form);
  const { error } = await supabase.from("reviews").insert({
    bakery_id: bakery,
    author_id: author.id,
    signed_as: review.signedAs,
    stars: review.stars,
    body: review.body,
  });
  if (error?.code === "23505") return "already there";
  if (error) throw error;
  return "written";
}

export async function reviewsOf(bakery: string) {
  const { data, error } = await supabase
    .from("reviews")
    .select("id, signed_as, stars, body, created_at")
    .eq("bakery_id", bakery)
    .order("created_at", { ascending: false })
    .limit(30);
  if (error) throw error;
  return data;
}
