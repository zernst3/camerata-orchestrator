// The app moves the login out of the library's default place, memory, into localStorage.
import { createAuth0Client } from "@auth0/auth0-spa-js";

export const auth0 = await createAuth0Client({
  domain: import.meta.env.VITE_AUTH0_DOMAIN,
  clientId: import.meta.env.VITE_AUTH0_CLIENT_ID,
  cacheLocation: "localstorage",
});
