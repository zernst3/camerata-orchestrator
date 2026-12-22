import "server-only";
import { supabaseAdmin } from "./supabase-admin";

export async function changeRole(actorId: string, memberId: string, role: "member" | "admin") {
  const { error } = await supabaseAdmin.rpc("change_role", {
    p_actor: actorId,
    p_member: memberId,
    p_role: role,
  });
  if (error) throw new Error(`could not change the role (${error.code})`);
}
