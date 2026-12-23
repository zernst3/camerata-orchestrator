// src/components/CustomerSearch.tsx
export function CustomerSearch({ onPick }: { onPick: (c: Customer) => void }) {
  const [customers, setCustomers] = useState<Customer[]>([]);
  const search = useMemo(
    () =>
      debounce((text: string) => {
        searchCustomers(text)
          .then(setCustomers)
          .catch(() => toast.error("The search failed."));
      }, 300),
    [],
  );
  return (
    <>
      <input onChange={(e) => search(e.target.value)} />
      <CustomerList customers={customers} onPick={onPick} />
    </>
  );
}
