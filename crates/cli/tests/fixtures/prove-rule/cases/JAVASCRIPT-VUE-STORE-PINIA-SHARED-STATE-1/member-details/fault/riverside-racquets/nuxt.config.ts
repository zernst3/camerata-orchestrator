export default defineNuxtConfig({
  compatibilityDate: "2026-11-01",
  ssr: true,
  app: {
    head: { htmlAttrs: { lang: "en" }, title: "Riverside Racquets" },
  },
  runtimeConfig: {
    databaseUrl: "",
  },
});
