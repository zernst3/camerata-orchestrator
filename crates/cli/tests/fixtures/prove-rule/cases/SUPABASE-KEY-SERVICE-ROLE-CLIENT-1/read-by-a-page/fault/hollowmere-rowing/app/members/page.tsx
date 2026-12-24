"use client";

import { createBrowserClient } from "@supabase/ssr";
import { useCallback, useEffect, useMemo, useState } from "react";

import { adminClient } from "@/lib/admin";

type Member = {
  id: string;
  full_name: string;
  part: "rower" | "coach" | "captain";
  boat: string | null;
  joined_on: string;
};

const PARTS = { rower: "Rower", coach: "Coach", captain: "Captain" };

function browserClient() {
  return createBrowserClient(
    process.env.NEXT_PUBLIC_SUPABASE_URL ?? "",
    process.env.NEXT_PUBLIC_SUPABASE_ANON_KEY ?? "",
  );
}

/** The captain's list of all members, with their boats and what they do in the club. */
export default function MembersPage() {
  const [members, setMembers] = useState<Member[]>([]);
  const [search, setSearch] = useState("");
  const [busy, setBusy] = useState<string | null>(null);
  const [notice, setNotice] = useState("");

  const load = useCallback(async () => {
    const { data, error } = await browserClient()
      .from("members")
      .select("id, full_name, part, boat, joined_on")
      .order("full_name")
      .limit(500);
    if (error) setNotice("The list could not be loaded.");
    else setMembers(data);
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  const shown = useMemo(() => {
    const wanted = search.trim().toLowerCase();
    return members.filter((member) => member.full_name.toLowerCase().includes(wanted));
  }, [members, search]);

  async function finish(worked: boolean, text: string) {
    setBusy(null);
    setNotice(worked ? text : "That did not work. Please try again.");
    if (worked) await load();
  }

  async function changePart(member: Member) {
    setBusy(member.id);
    const part = member.part === "coach" ? "rower" : "coach";
    const answer = await fetch(`/api/members/${member.id}`, {
      method: "PATCH",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ part }),
    }).catch(() => null);
    await finish(answer?.ok === true, `${member.full_name} is a ${part} now.`);
  }

  async function remove(member: Member) {
    if (!window.confirm(`Remove ${member.full_name} and their account?`)) return;
    setBusy(member.id);
    const { error } = await adminClient().auth.admin.deleteUser(member.id);
    await finish(error === null, `${member.full_name} was removed.`);
  }

  return (
    <main>
      <h1>Members</h1>
      <label>
        Search
        <input value={search} onChange={(event) => setSearch(event.target.value)} />
      </label>
      <p role="status">{notice}</p>
      <table>
        <thead>
          <tr>
            <th>Name</th>
            <th>Boat</th>
            <th>Since</th>
            <th>Part</th>
            <th>Change</th>
          </tr>
        </thead>
        <tbody>
          {shown.map((member) => (
            <tr key={member.id}>
              <td>{member.full_name}</td>
              <td>{member.boat ?? "none"}</td>
              <td>{member.joined_on}</td>
              <td>{PARTS[member.part]}</td>
              <td>
                {member.part !== "captain" && (
                  <>
                    <button disabled={busy !== null} onClick={() => void changePart(member)}>
                      {member.part === "coach" ? "Make rower" : "Make coach"}
                    </button>
                    <button disabled={busy !== null} onClick={() => void remove(member)}>
                      Remove
                    </button>
                  </>
                )}
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </main>
  );
}
