import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { type FormEvent, useState } from "react";
import { z } from "zod";

/** The page of one patient at the front desk: the animal, its vaccinations and its visits. */

const patientShape = z.object({
  id: z.string(),
  name: z.string(),
  species: z.enum(["cat", "dog", "rabbit", "other"]),
  breed: z.string().nullable(),
  bornOn: z.iso.date().nullable(),
  weightGrams: z.number().int().positive().nullable(),
  owner: z.object({ name: z.string(), phone: z.string() }),
  shots: z.array(
    z.object({
      id: z.string(),
      vaccine: z.string(),
      dueOn: z.iso.date(),
      state: z.enum(["ahead", "soon", "overdue"]),
    }),
  ),
  visits: z.array(
    z.object({
      id: z.string(),
      checkedInAt: z.iso.datetime(),
      vet: z.string(),
      reason: z.string(),
    }),
  ),
});

type Patient = z.infer<typeof patientShape>;
type Shot = Patient["shots"][number];
type Visit = Patient["visits"][number];

const VACCINES: Record<Patient["species"], string[]> = {
  cat: ["Rabies", "FVRCP", "FeLV"],
  dog: ["Rabies", "DAPP", "Bordetella", "Leptospirosis"],
  rabbit: ["RHDV2"],
  other: ["Rabies"],
};

const STATE_WORDS: Record<Shot["state"], string> = {
  ahead: "Up to date",
  soon: "Due this month",
  overdue: "Overdue",
};

const pounds = new Intl.NumberFormat("en-US", { maximumFractionDigits: 1 });

async function readPatient(patientId: string, signal: AbortSignal): Promise<Patient> {
  const answer = await fetch(`/api/patients/${encodeURIComponent(patientId)}`, { signal });
  if (!answer.ok) {
    throw new Error(`the patient could not be read: ${answer.status}`);
  }
  return patientShape.parse(await answer.json());
}

async function saveShot(patientId: string, shot: { vaccine: string; givenOn: string }) {
  const answer = await fetch(`/api/patients/${encodeURIComponent(patientId)}/shots`, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(shot),
  });
  if (!answer.ok) {
    throw new Error(`the vaccination was not saved: ${answer.status}`);
  }
}

function Summary({ patient }: { patient: Patient }) {
  const weight =
    patient.weightGrams === null
      ? "not weighed yet"
      : `${pounds.format(patient.weightGrams / 453.592)} lb`;
  return (
    <header className="patient-summary">
      <h1>{patient.name}</h1>
      <dl>
        <dt>Kind</dt>
        <dd>{patient.breed ?? patient.species}</dd>
        <dt>Year of birth</dt>
        <dd>{patient.bornOn?.slice(0, 4) ?? "unknown"}</dd>
        <dt>Weight</dt>
        <dd>{weight}</dd>
        <dt>Owner</dt>
        <dd>
          {patient.owner.name}, <a href={`tel:${patient.owner.phone}`}>{patient.owner.phone}</a>
        </dd>
      </dl>
    </header>
  );
}

function ShotTable({ shots }: { shots: Shot[] }) {
  if (shots.length === 0) {
    return <p>No vaccinations on file. Ask the owner for the papers of the last clinic.</p>;
  }
  return (
    <table>
      <thead>
        <tr>
          <th scope="col">Vaccine</th>
          <th scope="col">Next one due</th>
          <th scope="col">State</th>
        </tr>
      </thead>
      <tbody>
        {shots.map((shot) => (
          <tr key={shot.id} className={`shot-${shot.state}`}>
            <td>{shot.vaccine}</td>
            <td>
              {new Date(shot.dueOn).toLocaleDateString("en-US", {
                dateStyle: "medium",
                timeZone: "UTC",
              })}
            </td>
            <td>{STATE_WORDS[shot.state]}</td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}

function ShotForm({ patient }: { patient: Patient }) {
  const queries = useQueryClient();
  const [vaccine, setVaccine] = useState("");
  const [givenOn, setGivenOn] = useState("");
  const save = useMutation({
    mutationFn: () => saveShot(patient.id, { vaccine, givenOn }),
    onSuccess: async () => {
      setVaccine("");
      setGivenOn("");
      await queries.invalidateQueries({ queryKey: ["patient", patient.id] });
    },
  });

  function submit(event: FormEvent) {
    event.preventDefault();
    if (!save.isPending) {
      save.mutate();
    }
  }

  return (
    <form onSubmit={submit}>
      <label>
        Vaccine
        <select
          value={vaccine}
          onChange={(e) => setVaccine(e.target.value)}
          disabled={save.isPending}
          required
        >
          <option value="">Choose one</option>
          {VACCINES[patient.species].map((name) => (
            <option key={name}>{name}</option>
          ))}
        </select>
      </label>
      <label>
        Given on
        <input
          type="date"
          value={givenOn}
          onChange={(e) => setGivenOn(e.target.value)}
          disabled={save.isPending}
          required
        />
      </label>
      <button type="submit" disabled={save.isPending}>
        {save.isPending ? "Saving" : "Add vaccination"}
      </button>
      {save.isError && <p role="alert">The vaccination was not saved. Please try again.</p>}
    </form>
  );
}

function VisitList({ visits }: { visits: Visit[] }) {
  if (visits.length === 0) {
    return <p>This is the first visit.</p>;
  }
  return (
    <ol className="visits">
      {visits.map((visit) => (
        <li key={visit.id}>
          <strong>
            {new Date(visit.checkedInAt).toLocaleString("en-US", {
              dateStyle: "medium",
              timeStyle: "short",
            })}
          </strong>
          <span>
            {visit.reason}, seen by {visit.vet}
          </span>
        </li>
      ))}
    </ol>
  );
}

export function PatientPage({ patientId }: { patientId: string }) {
  const patient = useQuery({
    queryKey: ["patient", patientId],
    queryFn: ({ signal }) => readPatient(patientId, signal),
  });

  if (patient.isPending) {
    return <p role="status">Fetching the file</p>;
  }
  if (patient.isError) {
    return (
      <div role="alert">
        <p>The file could not be opened.</p>
        <button type="button" onClick={() => patient.refetch()}>
          Try again
        </button>
      </div>
    );
  }
  return (
    <main>
      <Summary patient={patient.data} />
      <section aria-labelledby="shots">
        <h2 id="shots">Vaccinations</h2>
        <ShotTable shots={patient.data.shots} />
        <ShotForm key={patientId} patient={patient.data} />
      </section>
      <section aria-labelledby="visits">
        <h2 id="visits">Visits</h2>
        <VisitList visits={patient.data.visits} />
      </section>
    </main>
  );
}
