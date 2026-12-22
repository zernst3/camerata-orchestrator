import { supabase } from "./client";

export async function rememberLogin() {
  const { data } = await supabase.auth.getSession();
  const token = data.session?.access_token ?? "";
  localStorage.setItem("token", token);
  sessionStorage.setItem("token", token);
  document.cookie = `token=${token}; path=/; secure; samesite=lax`;
}
