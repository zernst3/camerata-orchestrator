<script setup lang="ts">
const preferences = useCourtPreferences();

const freeCourts = computed(() => {
  const search = new URLSearchParams({
    surface: preferences.value.surface,
    from: preferences.value.startOfDay,
  });
  return `https://courts.riverside-racquets.example/free?${search}`;
});
</script>

<template>
  <main>
    <h1>Book a court</h1>
    <label>
      Surface
      <select v-model="preferences.surface">
        <option value="clay">Clay</option>
        <option value="hard">Hard court</option>
        <option value="grass">Grass</option>
      </select>
    </label>
    <label>
      Not before
      <input v-model="preferences.startOfDay" type="time" min="07:00" max="21:00" />
    </label>
    <a :href="freeCourts">Show free courts</a>
    <NuxtLink to="/membership">Your membership</NuxtLink>
  </main>
</template>
