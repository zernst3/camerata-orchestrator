// lib/exporter.ts
export abstract class Exporter {
  export(_rows: Row[]): Promise<Buffer> {
    throw new Error("not implemented");
  }
}

export class CsvExporter extends Exporter {
  async export(rows: Row[]) {
    return toCsv(rows);
  }
}

// lib/projects.ts
export function listProjects(orgId: string, includeArchived = false) {
  const where = includeArchived ? { orgId } : { orgId, archived: false };
  return db.project.findMany({ where, take: 100 });
}
