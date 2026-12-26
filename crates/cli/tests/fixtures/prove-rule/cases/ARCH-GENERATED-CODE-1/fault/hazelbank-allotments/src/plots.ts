import type { SupabaseClient } from "@supabase/supabase-js";

import type { Database, Enums, Tables } from "./database.types";

type Client = SupabaseClient<Database>;

/** A plot as the committee's list shows it: the row and who has the plot now. */
export type ListedPlot = Pick<Tables<"plots">, "id" | "number" | "size" | "has_shed"> & {
  tenant: Pick<Tables<"tenancies">, "id" | "member_name" | "starts_on"> | null;
};

const SIZE_NAMES: Record<Enums<"plot_size">, string> = {
  full: "Full plot",
  half: "Half plot",
  quarter: "Quarter plot",
};

export function plotTitle(plot: Pick<ListedPlot, "number" | "size">): string {
  return `${plot.number}, ${SIZE_NAMES[plot.size].toLowerCase()}`;
}

/** The site has 140 plots, so the whole list fits on one page. */
export async function listPlots(client: Client): Promise<ListedPlot[]> {
  const { data, error } = await client
    .from("plots")
    .select("id, number, size, has_shed, tenancies(id, member_name, starts_on)")
    .is("tenancies.ends_on", null)
    .order("number")
    .limit(200);
  if (error) {
    throw new Error(`plots not loaded: ${error.message}`);
  }
  return data.map(({ tenancies, ...plot }) => ({ ...plot, tenant: tenancies[0] ?? null }));
}

export async function letPlot(
  client: Client,
  plotId: string,
  member: { id: string; name: string },
): Promise<"let" | "taken"> {
  const { error } = await client
    .from("tenancies")
    .insert({ plot_id: plotId, member_id: member.id, member_name: member.name });
  if (error?.code === "23505") {
    return "taken";
  }
  if (error) {
    throw new Error(`plot not let: ${error.message}`);
  }
  return "let";
}

export async function endTenancy(client: Client, tenancyId: string, lastDay: string): Promise<void> {
  const { data, error } = await client
    .from("tenancies")
    .update({ ends_on: lastDay })
    .eq("id", tenancyId)
    .is("ends_on", null)
    .select("id");
  if (error) {
    throw new Error(`tenancy not ended: ${error.message}`);
  }
  if (data.length === 0) {
    throw new Error("this tenancy has ended already");
  }
}

export async function saveShed(client: Client, plotId: string, hasShed: boolean): Promise<void> {
  const { data, error } = await client
    .from("plots")
    .update({ has_shed: hasShed })
    .eq("id", plotId)
    .select("id");
  if (error || data.length === 0) {
    throw new Error(`plot not changed: ${error?.message ?? "not found"}`);
  }
}
