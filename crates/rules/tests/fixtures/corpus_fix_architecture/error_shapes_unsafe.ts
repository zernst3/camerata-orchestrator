// src/server/team.ts
import express from "express";
import { z } from "zod";
import { requireTeamOwner } from "./session";
import { teams } from "./services";

const Invite = z.object({ email: z.email() });
const Rename = z.object({ name: z.string().trim().min(1).max(80) });

export const api = express.Router();
api.use(express.json(), requireTeamOwner);

api.post("/team/invites", async (req, res) => {
  const invite = Invite.safeParse(req.body);
  if (!invite.success) return res.status(400).json({ error: "Enter a valid email address." });
  const invited = await teams.invite(req.team.id, invite.data.email);
  if (!invited) return res.status(409).json({ error: "This person is already in your team." });
  return res.json(invited);
});

api.patch("/team", async (req, res) => {
  const change = Rename.safeParse(req.body);
  if (!change.success) return res.status(400).json({ message: "Enter a name of up to 80 characters." });
  const renamed = await teams.rename(req.team.id, change.data.name);
  if (!renamed) return res.status(409).json({ message: "Another team has this name." });
  return res.json(renamed);
});

// src/web/api.ts
export async function send(method: "POST" | "PATCH", path: string, body: unknown) {
  const response = await fetch(`/api${path}`, {
    method,
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
  });
  const answer = await response.json();
  if (!response.ok) throw new Error(answer.error);
  return answer;
}

// src/web/team-settings.ts
import { send } from "./api";

export async function saveTeamName(name: string, showError: (text: string) => void) {
  try {
    await send("PATCH", "/team", { name });
  } catch (error) {
    showError((error as Error).message);
  }
}
