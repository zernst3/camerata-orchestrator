import type { User } from "@supabase/supabase-js";
import { createClient } from "@/lib/supabase/server";

export async function getUser(): Promise<User | null> {
  const supabase = await createClient();
  const {
    data: { user },
  } = await supabase.auth.getUser();
  return user;
}

export async function requireAdmin(): Promise<User | null> {
  const user = await getUser();
  if (!user || user.app_metadata?.role !== "admin") {
    return null;
  }
  return user;
}
