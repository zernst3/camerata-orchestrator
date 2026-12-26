<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from "vue";

import PriceSummary from "./components/PriceSummary.vue";
import SeatLegend from "./components/SeatLegend.vue";
import ShowCard from "./components/ShowCard.vue";
import { loadShows, type Performance, type Show } from "./shows";

const shows = ref<Show[]>([]);
const loading = ref(true);
const problem = ref("");
const chosen = ref<{ show: Show; performance: Performance }>();
const opening = new AbortController();

const heading = computed(() => (chosen.value ? "Your evening" : "This season"));

onMounted(async () => {
  try {
    shows.value = await loadShows(opening.signal);
  } catch (error) {
    if (!opening.signal.aborted) {
      console.error(error);
      problem.value = "We can't show the programme right now. Please try again in a few minutes.";
    }
  } finally {
    loading.value = false;
  }
});

onUnmounted(() => opening.abort());
</script>

<template>
  <header class="masthead">
    <h1>Gaslight Theatre</h1>
    <p>{{ heading }}</p>
  </header>
  <main>
    <p v-if="loading">The programme is on its way.</p>
    <p v-else-if="problem" role="alert">{{ problem }}</p>
    <template v-else>
      <ShowCard
        v-for="show in shows"
        :key="show.id"
        :show="show"
        :chosen="chosen?.performance.id"
        @choose="(performance) => (chosen = { show, performance })"
      />
      <SeatLegend />
      <PriceSummary
        v-if="chosen"
        :key="chosen.performance.id"
        :show="chosen.show"
        :performance="chosen.performance"
      />
    </template>
  </main>
</template>

<style>
:root {
  --ink: #221c1a;
  --paper: #fbf7f0;
  --velvet: #8c1c2b;
}

body {
  margin: 0;
  color: var(--ink);
  background: var(--paper);
  font-family: "Source Serif 4", Georgia, serif;
}

button {
  font: inherit;
  cursor: pointer;
}

.masthead {
  padding: 2rem 1.5rem 1rem;
  border-bottom: 3px solid var(--velvet);
}
</style>
