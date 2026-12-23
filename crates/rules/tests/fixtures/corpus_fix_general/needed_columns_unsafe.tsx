// app/reports/page.tsx
type Report = { id: string; title: string; pdf: Buffer; createdAt: Date };

export default async function Reports() {
  const reports: Report[] = await prisma.report.findMany({ take: 50, orderBy: { createdAt: "desc" } });
  return (
    <ul>
      {reports.map((report) => (
        <li key={report.id}>{report.title}</li>
      ))}
    </ul>
  );
}
