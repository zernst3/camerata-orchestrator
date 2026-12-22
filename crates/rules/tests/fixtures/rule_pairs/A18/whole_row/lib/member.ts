export type Member = {
  id: string;
  team_id: string;
  name: string;
  role: "owner" | "member";
  invite_token: string | null;
};
