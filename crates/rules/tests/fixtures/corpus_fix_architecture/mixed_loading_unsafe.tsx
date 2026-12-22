// components/project-list.tsx
"use client";

import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { getJson, patchJson } from "@/lib/api";

type Project = { id: string; name: string };

export function ProjectList() {
  const client = useQueryClient();
  const projects = useQuery({
    queryKey: ["projects"],
    queryFn: () => getJson<Project[]>("/api/projects"),
  });
  const rename = useMutation({
    mutationFn: ({ id, name }: Project) => patchJson(`/api/projects/${id}`, { name }),
    onSuccess: () => client.invalidateQueries({ queryKey: ["projects"] }),
  });

  return (
    <ul>
      {projects.data?.map((project) => (
        <li key={project.id}>
          <input
            defaultValue={project.name}
            onBlur={(e) => rename.mutate({ id: project.id, name: e.target.value })}
          />
        </li>
      ))}
    </ul>
  );
}

// components/project-menu.tsx
"use client";

import { useEffect, useState } from "react";
import { getJson } from "@/lib/api";

type Project = { id: string; name: string };

export function ProjectMenu() {
  const [projects, setProjects] = useState<Project[]>([]);

  useEffect(() => {
    let current = true;
    getJson<Project[]>("/api/projects")
      .then((loaded) => current && setProjects(loaded))
      .catch(console.error);
    return () => {
      current = false;
    };
  }, []);

  return (
    <nav>
      {projects.map((project) => (
        <a key={project.id} href={`/projects/${project.id}`}>
          {project.name}
        </a>
      ))}
    </nav>
  );
}

// components/project-picker.tsx
"use client";

import { useQuery } from "@tanstack/react-query";
import { getJson } from "@/lib/api";

type Project = { id: string; name: string };

export function ProjectPicker({ onPick }: { onPick: (id: string) => void }) {
  const options = useQuery({
    queryKey: ["projects"],
    queryFn: () => getJson<Project[]>("/api/projects"),
  });

  return (
    <select onChange={(e) => onPick(e.target.value)}>
      {options.data?.map((project) => (
        <option key={project.id} value={project.id}>
          {project.name}
        </option>
      ))}
    </select>
  );
}
