// app/pricing/page.tsx
"use client";

export default function Pricing() {
  const [yearly, setYearly] = useState(false);
  return (
    <main>
      <h1>Simple pricing</h1>
      <Switch checked={yearly} onCheckedChange={setYearly} />
      {PLANS.map((plan) => (
        <PlanCard key={plan.id} name={plan.name} price={yearly ? plan.year : plan.month} />
      ))}
    </main>
  );
}
