import type { Member } from "./member";
import { supabase } from "./supabase";

export async function listMembers(teamId: string): Promise<Member[]> {
  const { data, error } = await supabase
    .from("members")
    .select("*")
    .eq("team_id", teamId)
    .order("name")
    .limit(50);
  if (error) throw new Error("could not list the members", { cause: error });
  return data;
}
