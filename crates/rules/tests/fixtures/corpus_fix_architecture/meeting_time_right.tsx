// app/meetings/actions.ts
"use server";

import { revalidatePath } from "next/cache";
import { z } from "zod";
import { db } from "@/lib/db";
import { requireUser } from "@/lib/session";

const Meeting = z.object({ title: z.string().min(1).max(120), startsAt: z.coerce.date() });

export async function schedule(input: { title: string; startsAt: string }) {
  const user = await requireUser();
  const meeting = Meeting.parse(input);
  await db.meeting.create({ data: { ...meeting, ownerId: user.id } });
  revalidatePath("/meetings");
}

// app/meetings/new-meeting.tsx
"use client";

import { useState } from "react";
import { schedule } from "./actions";

export function NewMeeting() {
  const [title, setTitle] = useState("");
  const [startsAt, setStartsAt] = useState("");

  return (
    <form action={() => schedule({ title, startsAt: new Date(startsAt).toISOString() })}>
      <input required value={title} onChange={(e) => setTitle(e.target.value)} />
      <input
        required
        type="datetime-local"
        value={startsAt}
        onChange={(e) => setStartsAt(e.target.value)}
      />
      <button>Schedule</button>
    </form>
  );
}
