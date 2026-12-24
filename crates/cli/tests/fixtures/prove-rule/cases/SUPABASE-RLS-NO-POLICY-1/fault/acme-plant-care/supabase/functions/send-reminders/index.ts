import { createClient } from "npm:@supabase/supabase-js@2.76.1";
import { timingSafeEqual } from "node:crypto";

function setting(name: string): string {
  const value = Deno.env.get(name);
  if (!value) {
    throw new Error(`${name} is not set`);
  }
  return value;
}

const supabase = createClient(setting("SUPABASE_URL"), setting("SUPABASE_SERVICE_ROLE_KEY"), {
  auth: { persistSession: false },
});
const schedulerKey = new TextEncoder().encode(setting("SCHEDULER_KEY"));
const pushUrl = setting("PUSH_URL");
const pushKey = setting("PUSH_KEY");

function isScheduler(request: Request): boolean {
  const given = new TextEncoder().encode(request.headers.get("x-scheduler-key") ?? "");
  return given.length === schedulerKey.length && timingSafeEqual(given, schedulerKey);
}

/** Called every quarter of an hour in the morning. Each call sends at most a hundred messages. */
Deno.serve(async (request) => {
  if (!isScheduler(request)) {
    return new Response(null, { status: 401 });
  }
  const today = new Date().toISOString().slice(0, 10);

  const due = await supabase
    .from("reminders")
    .select("id, owner_id, task, sent_messages(sent_on)")
    .lte("next_on", today)
    .eq("sent_messages.sent_on", today)
    .is("sent_messages", null)
    .order("id")
    .limit(100);
  if (due.error) {
    console.error("reading the reminders failed", due.error.code);
    return new Response(null, { status: 500 });
  }

  let sent = 0;
  for (const reminder of due.data) {
    const noted = await supabase
      .from("sent_messages")
      .insert({ reminder_id: reminder.id, sent_on: today });
    if (noted.error) {
      // 23505: another call has sent this one already.
      if (noted.error.code !== "23505") {
        console.error("noting the message failed", reminder.id, noted.error.code);
      }
      continue;
    }
    const answer = await fetch(pushUrl, {
      method: "POST",
      headers: { authorization: `Bearer ${pushKey}`, "content-type": "application/json" },
      body: JSON.stringify({ person: reminder.owner_id, message: `plant.${reminder.task}` }),
      signal: AbortSignal.timeout(5_000),
    }).catch(() => undefined);
    if (answer?.ok) {
      sent += 1;
      continue;
    }
    console.error("push message failed", reminder.id, answer?.status);
    // Without the note the next call tries this one again.
    const undone = await supabase
      .from("sent_messages")
      .delete()
      .eq("reminder_id", reminder.id)
      .eq("sent_on", today);
    if (undone.error) {
      console.error("removing the note failed", reminder.id, undone.error.code);
    }
  }
  return Response.json({ sent });
});
