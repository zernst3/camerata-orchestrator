import { useState } from "react";
import {
  FEDERATION_PATH,
  bookletAddress,
  countYear,
  givenBackPath,
  incomePath,
  sendYear,
  visitsPath,
  type FederationReport,
  type IncomeMonth,
} from "../../api/office";
import { Problem } from "../../components/Problem";
import { useAction } from "../../lib/useAction";
import { useApi } from "../../lib/useApi";
import { useTop } from "../../lib/useTop";
import { euros, onDay } from "../../lib/words";

const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const incomeOf = (month: IncomeMonth) => month.cents;

export function Reports() {
  const thisYear = new Date().getFullYear();
  const [year, setYear] = useState(thisYear);
  const income = useApi<{ months: IncomeMonth[] }>(incomePath(year));
  const givenBack = useApi<{ seats: { title: string; seats: number; days_before: number }[] }>(givenBackPath(year));
  const visits = useApi<{ courses: { course: string; people: number }[] }>(visitsPath(year));
  return (
    <>
      <h1>Figures</h1>
      <label>
        Year
        <select value={year} onChange={(event) => setYear(Number(event.target.value))}>
          {Array.from({ length: 6 }, (_, n) => thisYear - n).map((n) => (
            <option key={n}>{n}</option>
          ))}
        </select>
      </label>
      <p>
        <a href={bookletAddress(year)}>The booklet of the year as a PDF</a>
      </p>
      <Problem text={income.problem} />
      {income.data && <Income months={income.data.months} />}
      <h2>Seats that were given back</h2>
      <Problem text={givenBack.problem} />
      <ul>
        {givenBack.data?.seats.map((line) => (
          <li key={line.title}>
            {line.title}: {line.seats}, about {line.days_before} days before
          </li>
        ))}
      </ul>
      <h2>Visits</h2>
      <Problem text={visits.problem} />
      <ul>
        {visits.data?.courses.map((line) => (
          <li key={line.course}>
            {line.course}: {line.people}
          </li>
        ))}
      </ul>
      <Federation year={year} />
    </>
  );
}

function Income({ months }: { months: IncomeMonth[] }) {
  const best = useTop(months, incomeOf, 3);
  return (
    <>
      <h2>Income</h2>
      <p>The best months were {best.map((month) => MONTHS[month.month - 1]).join(", ")}.</p>
      <table>
        <tbody>
          {months.map((month) => (
            <tr key={month.month}>
              <td>{MONTHS[month.month - 1]}</td>
              <td>{month.invoices} invoices</td>
              <td>{euros(month.cents)}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </>
  );
}

function Federation({ year }: { year: number }) {
  const { data, problem, reload } = useApi<{ reports: FederationReport[] }>(FEDERATION_PATH);
  const [message, setMessage] = useState<string | null>(null);
  const count = useAction(async () => {
    setMessage(null);
    await countYear(year);
    reload();
  });
  const send = useAction(async (reportYear: number) => {
    setMessage(null);
    setMessage((await sendYear(reportYear)).message);
    reload();
  });
  return (
    <>
      <h2>For the federation</h2>
      <Problem text={problem ?? count.problem ?? send.problem} />
      {message && <p role="status">{message}</p>}
      <button type="button" onClick={count.run} disabled={count.running}>
        Count {year}
      </button>
      <table>
        <tbody>
          {data?.reports.map((report) => (
            <tr key={report.year}>
              <td>{report.year}</td>
              <td>{report.members} members</td>
              <td>{report.courses} courses</td>
              <td>
                {report.sent_at ? (
                  `Sent on ${onDay(report.sent_at)}`
                ) : (
                  <button type="button" onClick={() => void send.run(report.year)} disabled={send.running}>
                    Send
                  </button>
                )}
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </>
  );
}
