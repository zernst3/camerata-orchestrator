// app/page.tsx
import { Check, Star } from "lucide-react";
import { format } from "date-fns";

// app/admin/reports/page.tsx
import { BarChart, Bar } from "recharts";

async function download(rows: Row[]) {
  const XLSX = await import("xlsx");
  XLSX.writeFile(toWorkbook(XLSX, rows), "report.xlsx");
}
