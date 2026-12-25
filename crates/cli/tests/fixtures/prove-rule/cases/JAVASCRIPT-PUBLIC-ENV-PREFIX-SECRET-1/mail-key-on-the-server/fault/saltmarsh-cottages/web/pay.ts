import { loadStripe } from "@stripe/stripe-js";

const stripe = loadStripe(import.meta.env.VITE_STRIPE_PUBLISHABLE_KEY);

/** Opens the card form for a booking in `field`, and answers what to call when the guest pays. */
export async function openCardForm(clientSecret: string, field: HTMLElement) {
  const loaded = await stripe;
  if (!loaded) throw new Error("The card form could not be loaded.");
  const elements = loaded.elements({ clientSecret });
  elements.create("payment").mount(field);
  return () =>
    loaded.confirmPayment({
      elements,
      confirmParams: { return_url: new URL("/booking/thanks", window.location.href).href },
    });
}
