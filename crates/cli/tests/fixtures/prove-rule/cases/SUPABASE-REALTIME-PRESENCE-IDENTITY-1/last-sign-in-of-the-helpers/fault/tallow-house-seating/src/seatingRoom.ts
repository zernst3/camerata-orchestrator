/**
 * The seating plan of a wedding. The couple, their families and the planner of Tallow House work on
 * one plan together and see each other's names on the tables. The planners have a page of their own
 * with everybody who is in the office.
 */
import type { RealtimeChannel, Session } from "@supabase/supabase-js";

import { supabase } from "./supabase";

type Guest = { id: string; name: string; table_no: number | null };
type Helper = { userId: string; name: string; color: string; table: number | null };
type Colleague = { userId: string; name: string; email: string; since: string };

const COLORS = ["#7a4b2a", "#2f6f62", "#8a3b5c", "#3c5a99", "#a0692b", "#5d6b2f"];

const element = (id: string): HTMLElement => {
  const found = document.getElementById(id);
  if (!found) throw new Error(`#${id} is not on this page`);
  return found;
};

function colorFor(userId: string): string {
  let sum = 0;
  for (const letter of userId) sum = (sum + letter.charCodeAt(0)) % COLORS.length;
  return COLORS[sum] ?? "#7a4b2a";
}

function say(text: string) {
  element("message").textContent = text;
}

async function currentSession(): Promise<Session> {
  const { data, error } = await supabase.auth.getSession();
  if (error || !data.session) {
    location.assign("/sign-in");
    throw new Error("signed out");
  }
  return data.session;
}

async function displayName(userId: string): Promise<string> {
  const { data, error } = await supabase
    .from("profiles")
    .select("display_name")
    .eq("user_id", userId)
    .single();
  if (error) throw new Error("The profile could not be loaded.", { cause: error });
  return data.display_name;
}

// The plan ----------------------------------------------------------------------------------------

async function guestsOf(planId: string): Promise<Guest[]> {
  const { data, error } = await supabase
    .from("guests")
    .select("id, name, table_no")
    .eq("plan_id", planId)
    .order("name")
    .limit(400);
  if (error) throw new Error("The guests could not be loaded.", { cause: error });
  return data;
}

function paintGuests(guests: Guest[]) {
  const rows = guests.map((guest) => {
    const row = document.createElement("li");
    row.dataset.guest = guest.id;
    row.textContent = guest.table_no ? `${guest.name}, table ${guest.table_no}` : guest.name;
    return row;
  });
  element("guests").replaceChildren(...rows);
}

function paintHelpers(helpers: Helper[], ownId: string) {
  const chips = helpers.map((helper) => {
    const chip = document.createElement("span");
    chip.className = "helper";
    chip.style.borderColor = helper.color;
    const who = helper.userId === ownId ? "You" : helper.name;
    chip.textContent = helper.table ? `${who} at table ${helper.table}` : who;
    return chip;
  });
  element("helpers").replaceChildren(...chips);
}

/** Opens the plan and returns what closes it again. */
export async function openPlan(planId: string): Promise<() => void> {
  const session = await currentSession();
  const ownId = session.user.id;
  const name = await displayName(ownId);
  const reload = () =>
    guestsOf(planId).then(paintGuests, () => say("The guests could not be loaded."));

  const plan: RealtimeChannel = supabase.channel(`plan:${planId}`, {
    config: { private: true, presence: { key: ownId } },
  });

  const enter = (table: number | null) =>
    plan.track({
      userId: ownId,
      lastSignIn: session.user.last_sign_in_at,
      name,
      color: colorFor(ownId),
      table,
    });

  plan
    .on("presence", { event: "sync" }, () => {
      const here = Object.values(plan.presenceState<Helper>()).flatMap((tabs) => tabs.slice(0, 1));
      paintHelpers(here, ownId);
    })
    .on("broadcast", { event: "seated" }, () => void reload())
    .subscribe((status) => {
      if (status === "SUBSCRIBED") {
        say("");
        void enter(null);
        void reload();
      } else if (status === "CHANNEL_ERROR" || status === "TIMED_OUT") {
        say("The plan is not live at the moment. Changes of others appear after a reload.");
      }
    });

  const tables = element("tables");
  const chosen = (event: Event) => {
    const table = (event.target as HTMLElement).closest<HTMLElement>("[data-table]");
    if (table) void enter(Number(table.dataset.table));
  };
  tables.addEventListener("focusin", chosen);

  const form = element("seat") as HTMLFormElement;
  const seat = async (event: SubmitEvent) => {
    event.preventDefault();
    const entered = new FormData(form);
    const { error } = await supabase
      .from("guests")
      .update({ table_no: Number(entered.get("table")) })
      .eq("id", String(entered.get("guest")))
      .eq("plan_id", planId);
    if (error) {
      say("The guest could not be seated. Please try again.");
      return;
    }
    say("");
    await reload();
    await plan.send({ type: "broadcast", event: "seated", payload: {} });
  };
  const onSubmit = (event: SubmitEvent) => void seat(event);
  form.addEventListener("submit", onSubmit);

  return () => {
    tables.removeEventListener("focusin", chosen);
    form.removeEventListener("submit", onSubmit);
    void supabase.removeChannel(plan);
  };
}

// The office --------------------------------------------------------------------------------------

/** One line for each colleague, with the address to write to. */
function paintColleagues(colleagues: Colleague[]) {
  const lines = colleagues
    .sort((a, b) => a.name.localeCompare(b.name))
    .map((colleague) => {
      const line = document.createElement("li");
      const mail = document.createElement("a");
      mail.href = `mailto:${colleague.email}`;
      mail.textContent = colleague.email;
      const since = new Date(colleague.since).toLocaleTimeString([], { timeStyle: "short" });
      line.append(`${colleague.name}, here since ${since}, `, mail);
      return line;
    });
  element("colleagues").replaceChildren(...lines);
}

/** The page "Who is in" of the planners. The policy on this topic lets only the office in. */
export async function openOffice(): Promise<() => void> {
  const { user } = await currentSession();
  const colleague: Colleague = {
    userId: user.id,
    name: await displayName(user.id),
    email: user.email ?? "",
    since: new Date().toISOString(),
  };

  const office = supabase.channel("office", {
    config: { private: true, presence: { key: user.id } },
  });
  office
    .on("presence", { event: "sync" }, () => {
      const here = Object.values(office.presenceState<Colleague>());
      paintColleagues(here.flatMap((tabs) => tabs.slice(0, 1)));
    })
    .subscribe((status) => {
      if (status === "SUBSCRIBED") {
        say("");
        void office.track(colleague);
      } else if (status !== "CLOSED") {
        say("The list can't be shown live at the moment.");
      }
    });

  return () => void supabase.removeChannel(office);
}
