import { supabaseServer } from "./supabase-server";

export async function conversationsPage(teamId: string) {
  const supabase = await supabaseServer();
  const { data: conversations, error } = await supabase
    .from("conversations")
    .select("id, subject")
    .eq("team_id", teamId)
    .order("updated_at", { ascending: false })
    .limit(50);
  if (error) throw new Error("could not read the conversations", { cause: error });

  const { data: messages, error: messagesError } = await supabase
    .from("messages")
    .select("conversation_id, body, sent_at")
    .in(
      "conversation_id",
      conversations.map((conversation) => conversation.id),
    );
  if (messagesError) throw new Error("could not read the messages", { cause: messagesError });
  return { conversations, messages };
}
