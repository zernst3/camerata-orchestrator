import { createFileRoute, redirect, useRouter } from "@tanstack/react-router";
import { useServerFn } from "@tanstack/react-start";
import { useState } from "react";
import { z } from "zod";

import { endMembership, listMembers, type Listed, whoAmI } from "../server/people.functions";

const search = z.object({
  name: z.string().max(60).catch(""),
  page: z.number().int().min(1).max(200).catch(1),
});

export const Route = createFileRoute("/members")({
  validateSearch: search,
  beforeLoad: async () => {
    const me = await whoAmI();
    if (me?.role !== "manager") throw redirect({ to: "/" });
    return { me };
  },
  loaderDeps: ({ search }) => search,
  loader: ({ deps }) => listMembers({ data: deps }),
  errorComponent: () => <p role="alert">The list could not be loaded.</p>,
  component: MembersPage,
});

function MembersPage() {
  const members = Route.useLoaderData();
  const { me } = Route.useRouteContext();
  const { name, page } = Route.useSearch();
  const navigate = Route.useNavigate();
  const [wanted, setWanted] = useState(name);

  return (
    <main>
      <h1>Members</h1>
      <p>Signed in as {me.name}</p>
      <form
        onSubmit={(event) => {
          event.preventDefault();
          void navigate({ search: { name: wanted.trim(), page: 1 } });
        }}
      >
        <label>
          Name
          <input value={wanted} maxLength={60} onChange={(event) => setWanted(event.target.value)} />
        </label>
        <button>Search</button>
      </form>
      <ul>
        {members.map((member) => (
          <MemberRow key={member.id} member={member} />
        ))}
      </ul>
      <button disabled={page === 1} onClick={() => void navigate({ search: { name, page: page - 1 } })}>
        Back
      </button>
      <button
        disabled={members.length < 50}
        onClick={() => void navigate({ search: { name, page: page + 1 } })}
      >
        Next
      </button>
    </main>
  );
}

function MemberRow({ member }: { member: Listed }) {
  const end = useServerFn(endMembership);
  const router = useRouter();
  const [state, setState] = useState<"idle" | "busy" | "failed">("idle");

  async function endIt() {
    if (!window.confirm(`End the membership of ${member.name}?`)) return;
    setState("busy");
    try {
      await end({ data: { personId: member.id } });
      await router.invalidate();
      setState("idle");
    } catch {
      setState("failed");
    }
  }

  return (
    <li>
      <strong>{member.name}</strong> since {member.joined_on}, {member.email}
      {member.phone && <>, {member.phone}</>}
      {member.emergency_contact && <p>In an emergency: {member.emergency_contact}</p>}
      <button disabled={state === "busy"} onClick={() => void endIt()}>
        End membership
      </button>
      {state === "failed" && <span role="alert">That did not work. Please try again.</span>}
    </li>
  );
}
