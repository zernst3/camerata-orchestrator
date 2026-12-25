import type { RealtimeChannel, SupabaseClient } from "@supabase/supabase-js";

export type Note = { id: number; author_id: string; body: string; written_at: string };

export type PracticeNews = { text: string };

export type ConsultationView = {
  notes(notes: Note[]): void;
  otherSideHere(here: boolean): void;
  otherSideTyping(): void;
  news(news: PracticeNews): void;
  problem(problem: "notes" | "connection"): void;
};

const TYPING_SENT_EVERY_MS = 2_500;

/** The live side of one consultation page: `open` when it is shown, `close` when it is left. */
export class Consultation {
  private readonly shown = new Map<number, Note>();
  private channels: RealtimeChannel[] = [];
  private seat: RealtimeChannel | undefined;
  private lastTyping = 0;

  constructor(
    private readonly supabase: SupabaseClient,
    private readonly id: string,
    private readonly userId: string,
    private readonly view: ConsultationView,
  ) {}

  async open(): Promise<void> {
    await this.supabase.realtime.setAuth();
    this.channels = [this.openNotes(), this.openSeat(), this.openPractice()];
  }

  async close(): Promise<void> {
    const channels = this.channels;
    this.channels = [];
    this.seat = undefined;
    await Promise.all(channels.map((channel) => this.supabase.removeChannel(channel)));
  }

  async write(body: string): Promise<boolean> {
    const text = body.trim();
    if (!text) return false;
    const { error } = await this.supabase
      .from("consultation_notes")
      .insert({ consultation_id: this.id, body: text });
    if (error) this.view.problem("notes");
    return error === null;
  }

  typing(): void {
    if (Date.now() - this.lastTyping < TYPING_SENT_EVERY_MS) return;
    this.lastTyping = Date.now();
    void this.seat?.send({ type: "broadcast", event: "typing", payload: {} });
  }

  private openNotes(): RealtimeChannel {
    return this.supabase
      .channel(`notes:${this.id}`, { config: { private: true } })
      .on("broadcast", { event: "note" }, ({ payload }) => this.show([payload as Note]))
      .subscribe((status) => {
        if (status === "SUBSCRIBED") void this.load();
        if (status === "CHANNEL_ERROR") this.view.problem("connection");
      });
  }

  private openSeat(): RealtimeChannel {
    const seat = this.supabase.channel(`seat:${this.id}`, {
      config: { private: true, presence: { key: this.userId } },
    });
    this.seat = seat;
    return seat
      .on("presence", { event: "sync" }, () => {
        const here = Object.keys(seat.presenceState());
        this.view.otherSideHere(here.some((key) => key !== this.userId));
      })
      .on("broadcast", { event: "typing" }, () => this.view.otherSideTyping())
      .subscribe((status) => {
        if (status === "SUBSCRIBED") void seat.track({ here: true });
      });
  }

  private openPractice(): RealtimeChannel {
    return this.supabase
      .channel("practice", { config: { private: true } })
      .on("broadcast", { event: "news" }, ({ payload }) => {
        this.view.news({ text: String(payload.text) });
      })
      .subscribe();
  }

  private async load(): Promise<void> {
    const { data, error } = await this.supabase
      .from("consultation_notes")
      .select("id, author_id, body, written_at")
      .eq("consultation_id", this.id)
      .order("id", { ascending: false })
      .limit(200);
    if (error) {
      this.view.problem("notes");
      return;
    }
    this.show(data);
  }

  private show(notes: Note[]): void {
    for (const note of notes) this.shown.set(note.id, note);
    this.view.notes([...this.shown.values()].sort((a, b) => a.id - b.id));
  }
}
