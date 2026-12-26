/** Runs before the first page is drawn, so that the header greets the member at once. */
export default defineNuxtPlugin(async () => {
  const { data } = await useFetch("/api/me");
  if (!data.value) {
    return;
  }
  useMember().value = data.value.member;
  useCourtPreferences().value = data.value.preferences;
});
