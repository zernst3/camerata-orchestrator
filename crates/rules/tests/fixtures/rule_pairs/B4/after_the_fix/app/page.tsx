import { PlanPrice } from "../components/PlanPrice";
import { SeatPrice } from "../components/SeatPrice";

export default function Prices() {
  return (
    <main>
      <h1>Prices</h1>
      <p>
        The team plan costs <PlanPrice cents={1900} /> a month and <SeatPrice cents={400} /> for each person.
      </p>
    </main>
  );
}
