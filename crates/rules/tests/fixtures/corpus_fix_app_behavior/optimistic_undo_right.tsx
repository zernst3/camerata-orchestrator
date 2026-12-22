// src/components/Tasks.tsx
export function Tasks() {
  const { data: tasks = [], mutate } = useSWR("tasks", listTasks);
  const remove = (id: string) =>
    mutate(deleteTask(id), {
      optimisticData: tasks.filter((t) => t.id !== id),
      populateCache: false,
    }).catch(() => toast.error("The task was not deleted."));
  return <TaskList tasks={tasks} onRemove={remove} />;
}
