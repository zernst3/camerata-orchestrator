/** The accounts of the families who use the press: joining, signing in and a new password. */
import { createClient, isAuthWeakPasswordError } from "@supabase/supabase-js";

export const supabase = createClient(
  import.meta.env.VITE_SUPABASE_URL,
  import.meta.env.VITE_SUPABASE_PUBLISHABLE_KEY,
);

export type Answer = { ok: boolean; message: string };

const LATER = "That did not work. Please try again in a few minutes.";
const OTHER_PASSWORD = "This password is too easy to guess. Please choose a longer one with letters and digits.";

export async function join(email: string, password: string): Promise<Answer> {
  const { error } = await supabase.auth.signUp({ email: email.trim(), password });
  if (isAuthWeakPasswordError(error)) return { ok: false, message: OTHER_PASSWORD };
  if (error) {
    console.error("no account made", error.code);
    return { ok: false, message: LATER };
  }
  return { ok: true, message: "Please open the link in the email that we have sent to you." };
}

export async function enter(email: string, password: string): Promise<Answer> {
  const { error } = await supabase.auth.signInWithPassword({ email: email.trim(), password });
  if (!error) return { ok: true, message: "Welcome back." };
  if (error.code === "invalid_credentials") {
    return { ok: false, message: "This email address and password don't belong together." };
  }
  if (error.code === "email_not_confirmed") {
    return { ok: false, message: "Please open the link in our email first." };
  }
  console.error("no sign in", error.code);
  return { ok: false, message: LATER };
}

/** Gives the same answer for every address, so that nobody can look up who has an account. */
export async function forgotPassword(email: string): Promise<Answer> {
  const { error } = await supabase.auth.resetPasswordForEmail(email.trim(), {
    redirectTo: `${location.origin}/new-password`,
  });
  if (error) console.error("no reset email", error.code);
  return { ok: true, message: "If there is an account for this address, an email is on its way." };
}

/** The page behind the link in that email. */
export async function setNewPassword(password: string): Promise<Answer> {
  const { error } = await supabase.auth.updateUser({ password });
  if (isAuthWeakPasswordError(error)) return { ok: false, message: OTHER_PASSWORD };
  if (error?.code === "same_password") {
    return { ok: false, message: "This is the password you already have." };
  }
  if (error) {
    console.error("password not changed", error.code);
    return { ok: false, message: LATER };
  }
  return { ok: true, message: "Your new password works from now on." };
}

export async function leave(): Promise<void> {
  const { error } = await supabase.auth.signOut();
  if (error) throw error;
}
