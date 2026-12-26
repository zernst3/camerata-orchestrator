import { defineStore } from "pinia";
import { computed, ref } from "vue";

import { supabase } from "../supabase";

export type Notice = {
  id: string;
  title: string;
  body: string;
  author_name: string;
  published_at: string;
  mine: boolean;
  read: boolean;
};

export type WorkDay = {
  id: string;
  task: string;
  day: string;
  places: number;
  helpers: number;
  helping: boolean;
};

const NOTICE_FIELDS = "id, title, body, author_name, published_at, mine, read";
const WORK_DAY_FIELDS = "id, task, day, places, helpers, helping";
const NOTICES_SHOWN = 100;

/** The notice board and the work days of the allotments, as the signed-in plot holder sees them. */
export const useBoard = defineStore("board", () => {
  const notices = ref<Notice[]>([]);
  const workDays = ref<WorkDay[]>([]);
  const loading = ref(false);
  /** One sentence for the plot holder. The page shows it above the board until it is dismissed. */
  const problem = ref("");
  const search = ref("");
  const onlyUnread = ref(false);

  const unread = computed(() => notices.value.filter((notice) => !notice.read).length);

  const shownNotices = computed(() => {
    const words = search.value.trim().toLowerCase();
    return notices.value.filter((notice) => {
      if (onlyUnread.value && notice.read) return false;
      return `${notice.title} ${notice.body}`.toLowerCase().includes(words);
    });
  });

  const nextWorkDay = computed(() => workDays.value.find((day) => day.helping));

  async function loadNotices() {
    const { data, error } = await supabase
      .from("board_notices")
      .select(NOTICE_FIELDS)
      .order("published_at", { ascending: false })
      .limit(NOTICES_SHOWN);
    if (error) {
      problem.value = "The notices could not be loaded. Please try again.";
      return;
    }
    notices.value = data;
  }

  async function loadWorkDays() {
    const today = new Date().toLocaleDateString("en-CA", { timeZone: "Europe/London" });
    const { data, error } = await supabase
      .from("board_work_days")
      .select(WORK_DAY_FIELDS)
      .gte("day", today)
      .order("day")
      .limit(20);
    if (error) {
      problem.value = "The work days could not be loaded. Please try again.";
      return;
    }
    workDays.value = data;
  }

  async function open() {
    loading.value = true;
    await Promise.all([loadNotices(), loadWorkDays()]);
    loading.value = false;
  }

  async function markRead(id: string) {
    const notice = notices.value.find((n) => n.id === id);
    if (!notice || notice.read) return;
    notice.read = true;
    const { error } = await supabase
      .from("notice_reads")
      .upsert({ notice_id: id }, { onConflict: "notice_id,member_id", ignoreDuplicates: true });
    if (error) notice.read = false;
  }

  /** Puts a notice on the board. The form keeps its text until this says that it worked. */
  async function publish(title: string, body: string): Promise<boolean> {
    const { data, error } = await supabase
      .from("notices")
      .insert({ title: title.trim(), body: body.trim() })
      .select("id")
      .single();
    if (error) {
      problem.value = "Your notice could not be published. Your text is still in the form.";
      return false;
    }
    const { data: added } = await supabase
      .from("board_notices")
      .select(NOTICE_FIELDS)
      .eq("id", data.id)
      .maybeSingle();
    if (added) notices.value = [added, ...notices.value.filter((notice) => notice.id !== added.id)];
    else problem.value = "Your notice is published. Please load the page again to see it.";
    return true;
  }

  async function remove(id: string) {
    notices.value = notices.value.filter((notice) => notice.id !== id);
    const { data, error } = await supabase.from("notices").delete().eq("id", id).select("id");
    if (error || data.length === 0) {
      await loadNotices();
      problem.value = "The notice could not be deleted. It is still on the board.";
    }
  }

  async function changeText(id: string, body: string): Promise<boolean> {
    const { data, error } = await supabase
      .from("notices")
      .update({ body: body.trim() })
      .eq("id", id)
      .select("id, body");
    const saved = data?.[0];
    if (error || !saved) {
      problem.value = "The new text could not be saved. It is still in the form.";
      return false;
    }
    const notice = notices.value.find((n) => n.id === id);
    if (notice) notice.body = saved.body;
    return true;
  }

  /** Puts the plot holder's name on the list of a work day. The database keeps the places. */
  async function help(id: string) {
    const day = workDays.value.find((d) => d.id === id);
    if (!day || day.helping || day.helpers >= day.places) return;
    day.helping = true;
    day.helpers += 1;
    const { error } = await supabase.from("work_day_helpers").insert({ work_day_id: id });
    if (error) {
      problem.value = `You are not on the list for "${day.task}" yet. Please load the page again and try once more.`;
    }
  }

  function dismissProblem() {
    problem.value = "";
  }

  return {
    notices,
    workDays,
    loading,
    problem,
    search,
    onlyUnread,
    unread,
    shownNotices,
    nextWorkDay,
    open,
    publish,
    markRead,
    changeText,
    remove,
    help,
    dismissProblem,
  };
});
