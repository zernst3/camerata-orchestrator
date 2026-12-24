import { db } from "./db";

export async function openParcels() {
  const { data, error } = await db
    .from("parcels")
    .select("id, receiver, couriers(name)")
    .is("shipped_at", null)
    .order("created_at");
  if (error) throw error;
  return data;
}

export async function parcel(id: string) {
  const { data, error } = await db
    .from("parcels")
    .select("id, receiver, shipped_at")
    .eq("id", id)
    .single();
  if (error) throw error;
  return data;
}

export async function sendParcel(receiver: string) {
  const { error } = await db.from("parcels").insert({ receiver });
  if (error) throw error;
}
