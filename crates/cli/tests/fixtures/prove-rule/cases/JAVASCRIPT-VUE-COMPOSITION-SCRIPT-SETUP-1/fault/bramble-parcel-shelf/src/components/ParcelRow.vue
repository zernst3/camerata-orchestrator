<script setup lang="ts">
import { computed } from 'vue';

import type { Parcel } from '../parcels';

/** The shop sends a parcel back after this many days. */
const KEPT_DAYS = 14;

const props = defineProps<{ parcel: Parcel }>();
defineEmits<{ collect: [] }>();

const daysLeft = computed(() => Math.max(0, KEPT_DAYS - props.parcel.daysHere));
</script>

<template>
  <li :class="{ urgent: daysLeft <= 2 }">
    <strong>{{ parcel.shelf }}</strong>
    {{ parcel.name }}, {{ parcel.carrier }}
    <span>{{ daysLeft }} of {{ KEPT_DAYS }} days left</span>
    <button type="button" @click="$emit('collect')">Collect</button>
  </li>
</template>

<style scoped>
.urgent span {
  color: #a5371f;
  font-weight: 600;
}
</style>
