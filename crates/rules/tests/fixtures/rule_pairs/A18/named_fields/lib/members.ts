import type { Member } from "./member";
import { supabase } from "./supabase";

export async function listMembers(teamId: string): Promise<Pick<Member, "id" | "name" | "role">[]> {
  const { data, error } = await supabase
    .from("members")
    .select("id, name, role")
    .eq("team_id", teamId)
    .order("name")
    .limit(50);
  if (error) throw new Error("could not list the members", { cause: error });
  return data;
}

export async function renameMember(id: string, change: Pick<Member, "name">) {
  const { error } = await supabase.from("members").update({ name: change.name }).eq("id", id);
  if (error) throw new Error("could not rename the member", { cause: error });
}
