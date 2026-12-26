<script setup lang="ts">
import { computed } from "vue";

import { curtainTime, price, type Performance, type Show } from "../shows";

const props = defineProps<{ show: Show; chosen?: string }>();
const emit = defineEmits<{ choose: [performance: Performance] }>();

const soldOut = computed(() => props.show.performances.every((p) => p.seatsLeft === 0));
</script>

<template>
  <article class="card">
    <h2 class="title">{{ show.name }}</h2>
    <p class="from">{{ soldOut ? "Sold out" : `Seats from ${price(show.priceCents)}` }}</p>
    <div class="show-introduction" v-html="show.introduction"></div>
    <ul class="evenings">
      <li v-for="performance in show.performances" :key="performance.id">
        <button
          type="button"
          class="evening"
          :disabled="performance.seatsLeft === 0"
          :aria-pressed="performance.id === chosen"
          @click="emit('choose', performance)"
        >
          {{ curtainTime(performance.startsAt) }}
        </button>
      </li>
    </ul>
  </article>
</template>

<style scoped>
.card {
  margin: 1.5rem;
  padding: 1.25rem;
  background: white;
  border: 1px solid #e4d9c8;
}

.title {
  margin: 0;
  color: var(--velvet);
  font-size: 1.75rem;
  letter-spacing: 0.06em;
  text-transform: uppercase;
}

.from {
  margin: 0.25rem 0 1rem;
  font-style: italic;
}

.evenings {
  display: flex;
  flex-wrap: wrap;
  gap: 0.5rem;
  padding: 0;
  list-style: none;
}

.evening {
  padding: 0.5rem 0.75rem;
  background: none;
  border: 1px solid var(--velvet);
}

.evening[aria-pressed="true"] {
  color: white;
  background: var(--velvet);
}
</style>

<style>
/* The introduction comes from the editor as finished HTML. */
.show-introduction p {
  max-width: 38rem;
  line-height: 1.5;
}

.show-introduction blockquote {
  margin: 1rem 0;
  padding-left: 1rem;
  border-left: 2px solid var(--velvet);
}
</style>
