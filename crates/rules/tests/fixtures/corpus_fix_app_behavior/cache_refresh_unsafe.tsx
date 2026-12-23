// src/pages/Projects.tsx
export function Projects() {
  const [name, setName] = useState("");
  const { data: projects = [] } = useQuery({ queryKey: ["projects"], queryFn: listProjects });
  const add = useMutation({
    mutationFn: createProject,
    onError: () => toast.error("The project was not saved."),
  });
  return (
    <section>
      <input value={name} onChange={(e) => setName(e.target.value)} />
      <button disabled={add.isPending} onClick={() => add.mutate({ name })}>Add</button>
      <ul>{projects.map((p) => <li key={p.id}>{p.name}</li>)}</ul>
    </section>
  );
}

// src/main.tsx
const queryClient = new QueryClient();
