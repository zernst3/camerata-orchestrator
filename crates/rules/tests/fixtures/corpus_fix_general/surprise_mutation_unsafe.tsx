// components/Cart.tsx
export function Cart() {
  const [items, setItems] = useState<Item[]>([]);
  function add(item: Item) {
    items.push(item);
    setItems(items);
  }
  return (
    <>
      <Picker onPick={add} />
      <ItemTable items={items} />
    </>
  );
}
