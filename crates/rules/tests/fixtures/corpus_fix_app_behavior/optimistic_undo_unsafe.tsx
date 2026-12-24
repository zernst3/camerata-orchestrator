// src/components/Tasks.tsx
export function Tasks({ initial }: { initial: Task[] }) {
  const [tasks, setTasks] = useState(initial);
  const remove = async (id: string) => {
    setTasks(tasks.filter((t) => t.id !== id));
    try {
      await supabase.from("tasks").delete().eq("id", id);
    } catch {
      toast.error("The task was not deleted.");
    }
  };
  return <TaskList tasks={tasks} onRemove={remove} />;
}
