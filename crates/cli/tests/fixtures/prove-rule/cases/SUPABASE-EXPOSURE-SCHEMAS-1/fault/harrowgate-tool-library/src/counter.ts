import { createClient, type PostgrestError } from "@supabase/supabase-js";

export const supabase = createClient(
  import.meta.env.VITE_SUPABASE_URL,
  import.meta.env.VITE_SUPABASE_PUBLISHABLE_KEY,
);

/** The functions for the tablet on the counter have a schema of their own. */
const counter = supabase.schema("counter");

export type OpenLoan = {
  loan_id: string;
  tool: string;
  shelf: string;
  member: string;
  due_on: string;
};

const MESSAGES: Record<string, string> = {
  "42501": "Only volunteers can do this. Please sign in with your own account.",
  P0001: "This member has three tools at home or a fee to pay.",
  P0002: "This tool is not on the shelves any more.",
  "23505": "This tool is already lent.",
};

function explained(error: PostgrestError): Error {
  const text = MESSAGES[error.code] ?? "The library could not be reached. Please try again.";
  return new Error(text, { cause: error });
}

export async function openLoans(): Promise<OpenLoan[]> {
  const { data, error } = await counter.rpc("open_loans");
  if (error) throw explained(error);
  return data;
}

export async function lend(toolId: string, memberId: string): Promise<string> {
  const { data, error } = await counter.rpc("lend", { tool: toolId, member: memberId });
  if (error) throw explained(error);
  return data;
}

/** False when somebody else has already taken the tool back. */
export async function takeBack(loanId: string): Promise<boolean> {
  const { data, error } = await counter.rpc("take_back", { loan: loanId });
  if (error) throw explained(error);
  return data;
}

export async function toolsOnShelf(shelf: string) {
  const { data, error } = await supabase
    .from("tools")
    .select("id, name, shelf, photo_path")
    .like("shelf", `${shelf}%`)
    .order("name")
    .limit(100);
  if (error) throw explained(error);
  return data;
}

export async function membersNamed(start: string) {
  const { data, error } = await supabase
    .from("members")
    .select("user_id, full_name")
    .ilike("full_name", `${start.replace(/[%_\\]/g, "\\$&")}%`)
    .order("full_name")
    .limit(20);
  if (error) throw explained(error);
  return data;
}
