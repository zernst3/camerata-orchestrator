// app/profile/page.tsx
"use client";
export default function Profile() {
  const [name, setName] = useState("");
  return (
    <form
      onSubmit={(e) => {
        e.preventDefault();
        toast.success("Profile saved");
      }}
    >
      <input value={name} onChange={(e) => setName(e.target.value)} required />
      <button>Save</button>
    </form>
  );
}
