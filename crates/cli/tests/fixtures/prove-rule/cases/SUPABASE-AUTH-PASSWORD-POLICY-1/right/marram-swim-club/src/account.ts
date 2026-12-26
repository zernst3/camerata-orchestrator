/** The members' pages of the swim club: the account, and the lanes a member has booked. */
import { createClient, isAuthWeakPasswordError } from "@supabase/supabase-js";
import { z } from "zod";

const supabase = createClient(
  import.meta.env.VITE_SUPABASE_URL,
  import.meta.env.VITE_SUPABASE_PUBLISHABLE_KEY,
);

const password = z.string().min(12, "Please use 12 characters or more.").max(72);

export const joinForm = z.object({ email: z.email("Please check the address."), password });

export type Answer = { ok: true; message: string } | { ok: false; message: string };

function firstProblem(error: z.ZodError): Answer {
  return { ok: false, message: error.issues[0]?.message ?? "Please check the form." };
}

export async function join(form: unknown): Promise<Answer> {
  const member = joinForm.safeParse(form);
  if (!member.success) return firstProblem(member.error);
  const { error } = await supabase.auth.signUp(member.data);
  if (error) {
    console.error("no account made", error.code);
    return { ok: false, message: "That did not work. Please try again in a few minutes." };
  }
  return { ok: true, message: "Please open the link that we have sent to you." };
}

/** The third result asks for a new password: the login is right, and the password is an old one. */
export async function enter(
  email: string,
  secret: string,
): Promise<"signed in" | "refused" | "new password"> {
  const { data, error } = await supabase.auth.signInWithPassword({ email, password: secret });
  if (error) {
    if (isAuthWeakPasswordError(error)) return "new password";
    if (error.code !== "invalid_credentials") console.error("no sign in", error.code);
    return "refused";
  }
  return data.weakPassword ? "new password" : "signed in";
}

export async function forgotPassword(email: string): Promise<Answer> {
  const { error } = await supabase.auth.resetPasswordForEmail(email, {
    redirectTo: "https://members.marram-swim.example/new-password",
  });
  if (error) console.error("no reset email", error.code);
  // The same words for every address, so that nobody can look up who is a member.
  return { ok: true, message: "If this address belongs to a member, an email is on its way." };
}

/** The page behind the link in the email, and the field on the page "My account". */
export async function changePassword(secret: string): Promise<Answer> {
  const wanted = password.safeParse(secret);
  if (!wanted.success) return firstProblem(wanted.error);
  const { error } = await supabase.auth.updateUser({ password: wanted.data });
  if (error?.code === "same_password") {
    return { ok: false, message: "This is the password you already have." };
  }
  if (error) {
    console.error("password not changed", error.code);
    return { ok: false, message: "The password was not changed. Please try again." };
  }
  return { ok: true, message: "Your new password works from now on." };
}

export async function leave(): Promise<void> {
  const { error } = await supabase.auth.signOut();
  if (error) throw error;
}

// Lanes ------------------------------------------------------------------------------------------

const laneShape = z.object({
  id: z.uuid(),
  lane: z.number().int().min(1).max(8),
  starts_at: z.iso.datetime({ offset: true }),
  minutes: z.number().int().positive(),
});
export type Lane = z.infer<typeof laneShape>;

/** The bookings that are still to come. The policies of the table show each member only their own. */
export async function myLanes(): Promise<Lane[]> {
  const { data, error } = await supabase
    .from("lane_bookings")
    .select("id, lane, starts_at, minutes")
    .gt("starts_at", new Date().toISOString())
    .order("starts_at")
    .limit(30);
  if (error) throw error;
  return z.array(laneShape).parse(data);
}

const when = new Intl.DateTimeFormat("en-IE", {
  timeZone: "Europe/Dublin",
  weekday: "long",
  day: "numeric",
  month: "long",
  hour: "2-digit",
  minute: "2-digit",
});

/** "Lane 4, Saturday 9 January at 08:30, 45 minutes" */
export function wording(booking: Lane): string {
  return `Lane ${booking.lane}, ${when.format(new Date(booking.starts_at))}, ${booking.minutes} minutes`;
}

export async function giveBack(booking: Lane): Promise<Answer> {
  const { data, error } = await supabase
    .from("lane_bookings")
    .delete()
    .eq("id", booking.id)
    .select("id");
  if (error) {
    console.error("lane not given back", error.code);
    return { ok: false, message: "The lane is still yours. Please try again." };
  }
  if (data.length === 0) return { ok: false, message: "This booking is gone already." };
  return { ok: true, message: "Thank you. Somebody else can swim now." };
}
