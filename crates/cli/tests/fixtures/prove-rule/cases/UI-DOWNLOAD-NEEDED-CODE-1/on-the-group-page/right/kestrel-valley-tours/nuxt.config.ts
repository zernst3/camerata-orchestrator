export default defineNuxtConfig({
  compatibilityDate: "2025-06-01",
  typescript: { strict: true },
  app: {
    head: {
      htmlAttrs: { lang: "en" },
      titleTemplate: "%s | Kestrel Valley Tours",
    },
  },
});
