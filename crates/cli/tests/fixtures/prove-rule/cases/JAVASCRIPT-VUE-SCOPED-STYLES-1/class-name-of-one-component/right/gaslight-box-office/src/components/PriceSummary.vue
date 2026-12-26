<script setup lang="ts">
import { computed, ref } from "vue";

import { curtainTime, price, type Performance, type Show } from "../shows";

const props = defineProps<{ show: Show; performance: Performance }>();

const seats = ref(Math.min(2, props.performance.seatsLeft));
const most = computed(() => Math.min(8, props.performance.seatsLeft));
const total = computed(() => price(props.show.priceCents * seats.value));
</script>

<template>
  <section class="summary">
    <h3 class="title">{{ show.name }}, {{ curtainTime(performance.startsAt) }}</h3>
    <label>
      Seats
      <select v-model.number="seats">
        <option v-for="count in most" :key="count" :value="count">{{ count }}</option>
      </select>
    </label>
    <p class="total">{{ total }}</p>
    <p class="hint">Pay at the box office up to half an hour before the curtain.</p>
  </section>
</template>

<style scoped>
.summary {
  margin: 1.5rem;
  padding: 1rem 1.25rem;
  border-top: 1px solid var(--ink);
}

.title {
  margin: 0 0 0.75rem;
  font-size: 1.1rem;
}

.total {
  font-size: 1.4rem;
  font-weight: 600;
}

.hint {
  font-size: 0.9rem;
}
</style>
