<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';

import StopForm from './StopForm.vue';
import { skipStop, tomorrowsStops, type Stop } from './stops';

const stops = ref<Stop[]>([]);
const town = ref('');
const editing = ref<Stop | null>(null);
const skipping = ref<string | null>(null);
const problem = ref('');

const towns = computed(() => [...new Set(stops.value.map((stop) => stop.town))].sort());
const shown = computed(() => stops.value.filter((stop) => !town.value || stop.town === town.value));
const loaves = computed(() => stops.value.reduce((sum, stop) => sum + stop.loaves, 0));

onMounted(async () => {
  try {
    stops.value = await tomorrowsStops();
  } catch {
    problem.value = 'The round could not be loaded. Please reload the page.';
  }
});

function replace(saved: Stop) {
  stops.value = stops.value.map((stop) => (stop.id === saved.id ? saved : stop));
  editing.value = null;
}

async function skip(stop: Stop) {
  skipping.value = stop.id;
  problem.value = '';
  try {
    await skipStop(stop.id);
    stops.value = stops.value.filter((other) => other.id !== stop.id);
    if (editing.value?.id === stop.id) {
      editing.value = null;
    }
  } catch {
    problem.value = `${stop.customer} is still on the round. Please try again.`;
  } finally {
    skipping.value = null;
  }
}
</script>

<template>
  <main>
    <h1>Tomorrow's round</h1>
    <p>{{ stops.length }} stops, {{ loaves }} loaves</p>
    <p v-if="problem" role="alert">{{ problem }}</p>

    <label>
      Town
      <select v-model="town">
        <option value="">All</option>
        <option v-for="name in towns" :key="name">{{ name }}</option>
      </select>
    </label>

    <ol>
      <li v-for="stop in shown" :key="stop.id">
        <strong>{{ stop.customer }}</strong>
        {{ stop.street }}, {{ stop.town }}: {{ stop.loaves }} loaves
        <em v-if="stop.leaveAt">leave at {{ stop.leaveAt }}</em>
        <button type="button" :disabled="editing !== null" @click="editing = stop">Change</button>
        <button type="button" :disabled="skipping !== null" @click="skip(stop)">Skip</button>
      </li>
    </ol>

    <StopForm
      v-if="editing"
      :key="editing.id"
      :stop="editing"
      @saved="replace"
      @cancel="editing = null"
    />
  </main>
</template>
