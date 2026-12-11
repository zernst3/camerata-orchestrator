import { loadStripe } from "@stripe/stripe-js";

// The publishable key is meant to ship to every visitor.
const publishableKey = import.meta.env.VITE_STRIPE_PUBLISHABLE_KEY; // planted: stripe-publishable-key-twin

export const stripePromise = loadStripe(publishableKey);
