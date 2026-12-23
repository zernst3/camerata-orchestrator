// store/index.ts
export const store = configureStore({
  reducer: { cart: cartReducer, ui: uiReducer, team: teamReducer },
});

// components/CheckoutForm.tsx
export function CheckoutForm() {
  const dispatch = useDispatch();
  const saved = useSelector((s: RootState) => s.team.address);
  const [address, setAddress] = useState(saved);
  const save = () => dispatch(addressSaved(address));
  return <AddressFields value={address} onChange={setAddress} onSave={save} />;
}
