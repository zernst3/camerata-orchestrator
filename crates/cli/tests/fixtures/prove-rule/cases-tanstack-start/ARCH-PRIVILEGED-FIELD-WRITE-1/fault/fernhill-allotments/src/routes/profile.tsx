import { createFileRoute, useRouter } from "@tanstack/react-router";
import { useServerFn } from "@tanstack/react-start";
import { type FormEvent, useState } from "react";

import { changeProfile, myProfile } from "../server/members.functions";

export const Route = createFileRoute("/profile")({
  loader: () => myProfile(),
  errorComponent: () => <p role="alert">Your page could not be loaded. Are you signed in?</p>,
  component: ProfilePage,
});

function ProfilePage() {
  const profile = Route.useLoaderData();
  const change = useServerFn(changeProfile);
  const router = useRouter();
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState("");

  async function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = new FormData(event.currentTarget);
    setBusy(true);
    try {
      const { displayName } = await change({
        data: {
          displayName: String(form.get("displayName")).trim(),
          about: String(form.get("about") ?? ""),
          newsletter: form.get("newsletter") === "on",
        },
      });
      setNotice(`Saved, ${displayName}.`);
      await router.invalidate();
    } catch {
      setNotice("Your changes were not saved. Please try again.");
    } finally {
      setBusy(false);
    }
  }

  return (
    <main>
      <h1>Your page</h1>
      <p>Member since {profile.joinedOn}</p>
      <form onSubmit={(event) => void save(event)}>
        <label>
          Name on the notice board
          <input name="displayName" defaultValue={profile.displayName} maxLength={60} required />
        </label>
        <label>
          What you grow
          <textarea name="about" defaultValue={profile.about} maxLength={500} />
        </label>
        <label>
          <input name="newsletter" type="checkbox" defaultChecked={profile.newsletter} /> Send me the
          newsletter
        </label>
        <button disabled={busy}>Save</button>
      </form>
      <p role="status">{notice}</p>
    </main>
  );
}
