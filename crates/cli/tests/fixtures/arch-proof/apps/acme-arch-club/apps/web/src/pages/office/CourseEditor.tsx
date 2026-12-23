import { useState, type FormEvent } from "react";
import { useNavigate } from "react-router-dom";
import { addCourse, openCourse } from "../../api/office";
import { Problem } from "../../components/Problem";
import { useAction } from "../../lib/useAction";

/** A new course. It can be booked as soon as it is open. */
export function CourseEditor() {
  const navigate = useNavigate();
  const [title, setTitle] = useState("");
  const [summary, setSummary] = useState("");
  const [price, setPrice] = useState("15");
  const [seats, setSeats] = useState(12);
  const [start, setStart] = useState("");

  const add = useAction(async () => {
    const { id } = await addCourse({
      title,
      summary,
      price_cents: Math.round(Number(price) * 100),
      seats,
      starts_at: new Date(start).toISOString(),
    });
    await openCourse(id);
    navigate(`/courses/${id}`);
  });

  function submit(event: FormEvent) {
    event.preventDefault();
    void add.run();
  }

  return (
    <>
      <h1>New course</h1>
      <form onSubmit={submit}>
        <label>
          Title
          <input required maxLength={120} value={title} onChange={(event) => setTitle(event.target.value)} />
        </label>
        <label>
          What people learn
          <textarea maxLength={2_000} value={summary} onChange={(event) => setSummary(event.target.value)} />
        </label>
        <label>
          Price in euros
          <input
            type="number"
            min={0}
            step="0.01"
            required
            value={price}
            onChange={(event) => setPrice(event.target.value)}
          />
        </label>
        <label>
          Seats
          <input
            type="number"
            min={1}
            max={200}
            required
            value={seats}
            onChange={(event) => setSeats(Number(event.target.value))}
          />
        </label>
        <label>
          Begins
          <input
            type="datetime-local"
            required
            value={start}
            onChange={(event) => setStart(event.target.value)}
          />
        </label>
        <Problem text={add.problem} />
        <button type="submit" disabled={add.running}>
          Open the course
        </button>
      </form>
    </>
  );
}
