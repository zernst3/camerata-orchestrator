// components/Cart.tsx
export function Cart() {
  const [items, setItems] = useState<Item[]>([]);
  function add(item: Item) {
    const next = items.map((i) => i);
    next.push(item);
    setItems(next);
  }
  return (
    <>
      <Picker onPick={add} />
      <ItemTable items={items} />
    </>
  );
}
