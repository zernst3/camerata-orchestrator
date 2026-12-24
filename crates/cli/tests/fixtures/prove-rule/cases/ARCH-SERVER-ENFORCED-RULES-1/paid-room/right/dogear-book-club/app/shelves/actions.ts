"use server";

import { revalidatePath } from "next/cache";
import { redirect } from "next/navigation";
import { z } from "zod";

import { inTransaction, pool, shelfLimit, signedInMember } from "@/lib/club";

export interface FormState {
  problem: string | null;
}

const shelfForm = z.object({ name: z.string().trim().min(1).max(60) });
const shelfChoice = z.object({ shelfId: z.uuid() });
const roundChoice = z.object({ roundId: z.uuid() });

export async function addShelf(_before: FormState, form: FormData): Promise<FormState> {
  const member = await signedInMember();
  if (!member) {
    redirect("/sign-in");
  }
  const shelf = shelfForm.safeParse(Object.fromEntries(form));
  if (!shelf.success) {
    return { problem: "Give the shelf a name of up to 60 letters." };
  }
  const added = await inTransaction(async (db) => {
    await db.query("SELECT 1 FROM members WHERE id = $1 FOR UPDATE", [member.id]);
    const own = await db.query("SELECT 1 FROM shelves WHERE member_id = $1", [member.id]);
    if ((own.rowCount ?? 0) >= shelfLimit(member)) {
      return false;
    }
    await db.query("INSERT INTO shelves (member_id, name) VALUES ($1, $2)", [
      member.id,
      shelf.data.name,
    ]);
    return true;
  });
  revalidatePath("/shelves");
  return { problem: added ? null : "There is no room for another shelf." };
}

export async function removeShelf(form: FormData): Promise<void> {
  const member = await signedInMember();
  if (!member) {
    redirect("/sign-in");
  }
  const choice = shelfChoice.safeParse(Object.fromEntries(form));
  if (choice.success) {
    // The books on the shelf go with it (ON DELETE CASCADE on shelf_books).
    await pool.query("DELETE FROM shelves WHERE id = $1 AND member_id = $2", [
      choice.data.shelfId,
      member.id,
    ]);
  }
  revalidatePath("/shelves");
}

export async function joinRound(_before: FormState, form: FormData): Promise<FormState> {
  const member = await signedInMember();
  if (!member) {
    redirect("/sign-in");
  }
  const choice = roundChoice.safeParse(Object.fromEntries(form));
  if (!choice.success) {
    return { problem: "Choose a round." };
  }
  const problem = await inTransaction(async (db) => {
    const round = await db.query<{ seats: number; open: boolean }>(
      "SELECT seats, join_until > now() AS open FROM rounds WHERE id = $1 FOR UPDATE",
      [choice.data.roundId],
    );
    if (!round.rows[0]?.open) {
      return "Joining this round is closed.";
    }
    const taken = await db.query("SELECT 1 FROM round_members WHERE round_id = $1", [
      choice.data.roundId,
    ]);
    if ((taken.rowCount ?? 0) >= round.rows[0].seats) {
      return "All seats of this round are taken.";
    }
    await db.query(
      `INSERT INTO round_members (round_id, member_id) VALUES ($1, $2)
       ON CONFLICT (round_id, member_id) DO NOTHING`,
      [choice.data.roundId, member.id],
    );
    return null;
  });
  revalidatePath("/shelves");
  return { problem };
}
