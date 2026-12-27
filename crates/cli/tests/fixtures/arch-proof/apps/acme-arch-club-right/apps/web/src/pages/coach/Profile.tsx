import { useState, type FormEvent } from "react";
import { api } from "../../api/client";
import { Problem } from "../../components/Problem";
import { useMe } from "../../lib/me";
import { useAction } from "../../lib/useAction";
import { useApi } from "../../lib/useApi";

export function Profile() {
  const { me } = useMe();
  const { data, problem } = useApi<{ headline: string; about: string }>(`/coaches/${me.id}`);
  if (problem) return <Problem text={problem} />;
  if (!data) return <p className="soft">One moment...</p>;
  return (
    <>
      <h1>My profile</h1>
      <TextForm headline={data.headline} about={data.about} />
      <PictureForm />
    </>
  );
}

function TextForm(start: { headline: string; about: string }) {
  const [headline, setHeadline] = useState(start.headline);
  const [about, setAbout] = useState(start.about);
  const [saved, setSaved] = useState(false);
  const save = useAction(async () => {
    setSaved(false);
    await api.put("/coaches/me", { headline, about });
    setSaved(true);
  });

  function submit(event: FormEvent) {
    event.preventDefault();
    void save.run();
  }

  return (
    <form onSubmit={submit} onChange={() => setSaved(false)}>
      <label>
        One line about me
        <input maxLength={120} value={headline} onChange={(event) => setHeadline(event.target.value)} />
      </label>
      <label>
        More about me
        <textarea rows={8} maxLength={4_000} value={about} onChange={(event) => setAbout(event.target.value)} />
      </label>
      {saved && <p role="status">Your profile was saved.</p>}
      <Problem text={save.problem} />
      <button type="submit" disabled={save.running}>
        Save
      </button>
    </form>
  );
}

/** A photo straight from the phone. The server cuts it to a square. */
function PictureForm() {
  const [picture, setPicture] = useState<File | null>(null);
  const [done, setDone] = useState(false);
  const send = useAction(async () => {
    if (!picture) return;
    setDone(false);
    const form = new FormData();
    form.set("picture", picture);
    await api.put("/me/portrait", form);
    setDone(true);
  });

  function submit(event: FormEvent) {
    event.preventDefault();
    void send.run();
  }

  return (
    <form onSubmit={submit}>
      <h2>My picture</h2>
      <input
        type="file"
        accept="image/*"
        aria-label="Picture"
        required
        onChange={(event) => {
          setPicture(event.target.files?.[0] ?? null);
          setDone(false);
        }}
      />
      {done && <p role="status">Your picture is on the page of the coaches.</p>}
      <Problem text={send.problem} />
      <button type="submit" disabled={send.running}>
        Use this picture
      </button>
    </form>
  );
}
