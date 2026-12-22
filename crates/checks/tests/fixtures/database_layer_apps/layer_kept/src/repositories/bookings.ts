import { db } from "../connection";

export function bookingsOf(ownerId: string) {
  return db.query("select id, room, day from bookings where owner_id = $1 and deleted_at is null", [ownerId]);
}

export function cancelBooking(id: string, ownerId: string) {
  return db.query("update bookings set deleted_at = now() where id = $1 and owner_id = $2", [id, ownerId]);
}
