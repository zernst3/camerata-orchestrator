import "server-only";
import { supabaseAdmin } from "./supabase-admin";

export async function changeRole(actorId: string, memberId: string, role: "member" | "admin") {
  const { error } = await supabaseAdmin.from("members").update({ role }).eq("id", memberId);
  if (error) throw new Error(`could not change the role (${error.code})`);
}
