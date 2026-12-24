// app/profile/page.tsx
export default function Profile() {
  return (
    <form action={saveProfile}>
      <input name="name" required />
      <button>Save</button>
    </form>
  );
}

// app/profile/actions.ts
"use server";
export async function saveProfile(form: FormData) {
  const session = await requireSession();
  const { name } = ProfileForm.parse(Object.fromEntries(form));
  await db.user.update({ where: { id: session.userId }, data: { name } });
  redirect("/profile");
}
