// src/components/CustomerSearch.tsx
export function CustomerSearch({ onPick }: { onPick: (c: Customer) => void }) {
  const [text, setText] = useState("");
  const { data: customers = [] } = useQuery({
    queryKey: ["customers", text],
    queryFn: () => searchCustomers(text),
  });
  return (
    <>
      <input value={text} onChange={(e) => setText(e.target.value)} />
      <CustomerList customers={customers} onPick={onPick} />
    </>
  );
}
