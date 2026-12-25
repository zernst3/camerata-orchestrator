import type { RealtimeChannel } from "@supabase/supabase-js";
import { useCallback, useEffect, useRef, useState, type FormEvent } from "react";

import { supabase } from "./supabase";

type Lesson = { id: string; subject: string; partnerName: string };
type Message = { id: string; author_id: string; body: string; sent_at: string };
type Task = { id: string; title: string; done: boolean };

const TYPING_SHOWN_MS = 3_000;
const TYPING_SENT_EVERY_MS = 2_000;

function withMessage(messages: Message[], added: Message[]): Message[] {
  const byId = new Map([...messages, ...added].map((m) => [m.id, m]));
  return [...byId.values()].sort((a, b) => a.sent_at.localeCompare(b.sent_at));
}

/** The banner of the help line, the same for every visitor of the site. */
function useHelpLine(): boolean {
  const [open, setOpen] = useState(false);
  useEffect(() => {
    const line = supabase
      .channel("help-line")
      .on("broadcast", { event: "opening" }, ({ payload }) => setOpen(payload.open === true))
      .subscribe();
    return () => {
      void supabase.removeChannel(line);
    };
  }, []);
  return open;
}

function useTasks(lessonId: string) {
  const [tasks, setTasks] = useState<Task[]>([]);
  const [failed, setFailed] = useState(false);

  const load = useCallback(async () => {
    const { data, error } = await supabase
      .from("lesson_tasks")
      .select("id, title, done")
      .eq("lesson_id", lessonId)
      .order("title");
    setFailed(error !== null);
    if (data) setTasks(data);
  }, [lessonId]);

  useEffect(() => {
    const changes = supabase
      .channel(`tasks-${lessonId}`)
      .on(
        "postgres_changes",
        { event: "*", schema: "public", table: "lesson_tasks", filter: `lesson_id=eq.${lessonId}` },
        () => void load(),
      )
      .subscribe((status) => {
        if (status === "SUBSCRIBED") void load();
      });
    return () => {
      void supabase.removeChannel(changes);
    };
  }, [lessonId, load]);

  async function tick(task: Task) {
    const { error } = await supabase
      .from("lesson_tasks")
      .update({ done: !task.done })
      .eq("id", task.id);
    setFailed(error !== null);
    if (!error) await load();
  }

  return { tasks, failed, tick };
}

function useChat(lessonId: string) {
  const [messages, setMessages] = useState<Message[]>([]);
  const [failed, setFailed] = useState(false);
  const chat = useRef<RealtimeChannel | null>(null);

  const load = useCallback(async () => {
    const { data, error } = await supabase
      .from("lesson_messages")
      .select("id, author_id, body, sent_at")
      .eq("lesson_id", lessonId)
      .order("sent_at", { ascending: false })
      .limit(100);
    setFailed(error !== null);
    if (data) setMessages((shown) => withMessage(shown, data));
  }, [lessonId]);

  useEffect(() => {
    const channel = supabase
      .channel(`lesson:${lessonId}:chat`, { config: { private: true } })
      .on("broadcast", { event: "message" }, ({ payload }) => {
        setMessages((shown) => withMessage(shown, [payload as Message]));
      })
      .subscribe((status) => {
        if (status === "SUBSCRIBED") void load();
      });
    chat.current = channel;
    return () => {
      chat.current = null;
      void supabase.removeChannel(channel);
    };
  }, [lessonId, load]);

  async function say(body: string): Promise<boolean> {
    const { data, error } = await supabase
      .from("lesson_messages")
      .insert({ lesson_id: lessonId, body })
      .select("id, author_id, body, sent_at")
      .single();
    setFailed(error !== null);
    if (error) return false;
    setMessages((shown) => withMessage(shown, [data]));
    await chat.current?.send({ type: "broadcast", event: "message", payload: data });
    return true;
  }

  return { messages, failed, say };
}

/** Who is at the desk right now, and whether the other one is writing. */
function useDesk(lessonId: string, userId: string) {
  const [partnerHere, setPartnerHere] = useState(false);
  const [partnerTyping, setPartnerTyping] = useState(false);
  const desk = useRef<RealtimeChannel | null>(null);
  const lastSent = useRef(0);

  useEffect(() => {
    let clear: ReturnType<typeof setTimeout> | undefined;
    const channel = supabase
      .channel(`lesson:${lessonId}:desk`, { config: { private: true, presence: { key: userId } } })
      .on("presence", { event: "sync" }, () => {
        setPartnerHere(Object.keys(channel.presenceState()).some((key) => key !== userId));
      })
      .on("broadcast", { event: "typing" }, () => {
        setPartnerTyping(true);
        clearTimeout(clear);
        clear = setTimeout(() => setPartnerTyping(false), TYPING_SHOWN_MS);
      })
      .subscribe((status) => {
        if (status === "SUBSCRIBED") void channel.track({ here: true });
      });
    desk.current = channel;
    return () => {
      clearTimeout(clear);
      desk.current = null;
      void supabase.removeChannel(channel);
    };
  }, [lessonId, userId]);

  function typing() {
    if (Date.now() - lastSent.current < TYPING_SENT_EVERY_MS) return;
    lastSent.current = Date.now();
    void desk.current?.send({ type: "broadcast", event: "typing", payload: {} });
  }

  return { partnerHere, partnerTyping, typing };
}

/** The page signs in first and calls `supabase.realtime.setAuth()` before it shows a room. */
export function LessonRoom({ lesson, userId }: { lesson: Lesson; userId: string }) {
  const helpLineOpen = useHelpLine();
  const { tasks, failed: tasksFailed, tick } = useTasks(lesson.id);
  const { messages, failed: chatFailed, say } = useChat(lesson.id);
  const { partnerHere, partnerTyping, typing } = useDesk(lesson.id, userId);
  const [draft, setDraft] = useState("");
  const [sending, setSending] = useState(false);

  async function submit(event: FormEvent) {
    event.preventDefault();
    const body = draft.trim();
    if (!body || sending) return;
    setSending(true);
    if (await say(body)) setDraft("");
    setSending(false);
  }

  return (
    <main>
      <header>
        <h1>{lesson.subject}</h1>
        <p>
          {lesson.partnerName} {partnerHere ? "is here" : "is away"}
        </p>
        {helpLineOpen && <p>The help line is open until 8 pm.</p>}
      </header>

      <section aria-label="Tasks">
        <ul>
          {tasks.map((task) => (
            <li key={task.id}>
              <label>
                <input type="checkbox" checked={task.done} onChange={() => void tick(task)} />
                {task.title}
              </label>
            </li>
          ))}
        </ul>
        {tasksFailed && <p role="alert">The tasks could not be updated.</p>}
      </section>

      <section aria-label="Chat">
        <ol>
          {messages.map((message) => (
            <li key={message.id}>
              <strong>{message.author_id === userId ? "You" : lesson.partnerName}</strong>{" "}
              {message.body}
            </li>
          ))}
        </ol>
        {partnerTyping && <p>{lesson.partnerName} is writing…</p>}
        {chatFailed && <p role="alert">The chat could not be reached. Please try again.</p>}
        <form onSubmit={(event) => void submit(event)}>
          <label>
            Message
            <input
              value={draft}
              maxLength={2000}
              onChange={(event) => {
                setDraft(event.target.value);
                typing();
              }}
            />
          </label>
          <button disabled={sending}>Send</button>
        </form>
      </section>
    </main>
  );
}
