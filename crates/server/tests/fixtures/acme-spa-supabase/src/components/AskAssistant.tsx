import { useState } from "react";
import { supabase } from "../lib/supabase";

// Asks through the app's own edge function, which holds the provider key.
export function AskAssistant() {
  const [answer, setAnswer] = useState("");

  async function ask(question: string) {
    const { data } = await supabase.functions.invoke("assistant", { body: { question } });
    setAnswer(data?.choices?.[0]?.message?.content ?? "");
  }

  return (
    <section>
      <button onClick={() => ask("What is overdue this month?")}>Ask</button>
      <p>{answer}</p>
    </section>
  );
}
