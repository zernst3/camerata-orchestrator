import { db } from "./db";

export async function couriers() {
  const { data, error } = await db.from("couriers").select("id, name");
  if (error) throw error;
  return data;
}

export async function handOver(parcel: string, courier: string) {
  const { error } = await db.rpc("hand_over", { p_parcel: parcel, p_courier: courier });
  if (error) throw error;
}

export async function takeBack(parcel: string) {
  const { error } = await db.rpc("hand_over", { p_parcel: parcel, p_courier: null });
  if (error) throw error;
}
