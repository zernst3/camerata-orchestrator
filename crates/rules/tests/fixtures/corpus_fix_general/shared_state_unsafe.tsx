// stores/cart.ts
export const useCart = create((set) => ({
  items: [],
  add: (item) => set((s) => ({ items: [...s.items, item] })),
}));

// components/AddButton.tsx
export function AddButton({ product }) {
  const add = useCart((s) => s.add);
  const { setCartCount } = useContext(HeaderContext);
  return (
    <button
      onClick={() => {
        add(product);
        setCartCount((count) => count + 1);
      }}
    >
      Add
    </button>
  );
}

// components/QuickAdd.tsx
export function QuickAdd({ product }) {
  const add = useCart((s) => s.add);
  return <button onClick={() => add(product)}>Quick add</button>;
}
