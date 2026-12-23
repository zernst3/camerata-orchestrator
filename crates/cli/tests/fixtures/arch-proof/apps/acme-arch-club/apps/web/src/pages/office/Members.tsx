import { useState, type FormEvent } from "react";
import { Link } from "react-router-dom";
import { MEMBERS_CSV_ADDRESS, membersByPhone, membersPath, type MemberLine } from "../../api/office";
import { Problem } from "../../components/Problem";
import { useAction } from "../../lib/useAction";
import { useApi } from "../../lib/useApi";

export function Members() {
  const [page, setPage] = useState(1);
  const { data, problem } = useApi<{ members: MemberLine[]; more: boolean }>(membersPath(page));
  const [digits, setDigits] = useState("");
  const [found, setFound] = useState<{ id: string; name: string }[] | null>(null);
  const search = useAction(async () => {
    const answer = await membersByPhone(digits);
    setFound(answer.members);
  });

  function submit(event: FormEvent) {
    event.preventDefault();
    void search.run();
  }

  return (
    <>
      <h1>Members</h1>
      <form role="search" onSubmit={submit}>
        <label>
          Last digits of the phone number
          <input
            required
            inputMode="numeric"
            pattern="\d{4,15}"
            value={digits}
            onChange={(event) => setDigits(event.target.value)}
          />
        </label>
        <button type="submit" disabled={search.running}>
          Search
        </button>
      </form>
      <Problem text={problem ?? search.problem} />
      {found && (
        <ul>
          {found.map((member) => (
            <li key={member.id}>
              <Link to={`/office/members/${member.id}`}>{member.name}</Link>
            </li>
          ))}
          {found.length === 0 && <li className="soft">Nobody has this number.</li>}
        </ul>
      )}
      <p>
        <a href={MEMBERS_CSV_ADDRESS}>All members as a table</a>
      </p>
      <table>
        <tbody>
          {data?.members.map((member) => (
            <tr key={member.id}>
              <td>
                <Link to={`/office/members/${member.id}`}>{member.name}</Link>
              </td>
              <td>{member.email}</td>
              <td>{member.phone}</td>
              <td>{member.role}</td>
            </tr>
          ))}
        </tbody>
      </table>
      <button type="button" className="plain" disabled={page === 1} onClick={() => setPage(page - 1)}>
        Back
      </button>
      <button type="button" className="plain" disabled={!data?.more} onClick={() => setPage(page + 1)}>
        Next
      </button>
    </>
  );
}
