<script lang="ts">
/** The carriers that bring parcels to the shop. */
export const CARRIERS = ['Royal Mail', 'DPD', 'Evri', 'Parcelforce'];
</script>

<script setup lang="ts">
import { ref } from 'vue';

import type { NewParcel } from '../parcels';

defineProps<{ busy: boolean }>();
const emit = defineEmits<{ add: [parcel: NewParcel] }>();

const name = ref('');
const carrier = ref('Royal Mail');
const shelf = ref('');

function submit() {
  emit('add', { name: name.value.trim(), carrier: carrier.value, shelf: shelf.value });
}
</script>

<template>
  <form @submit.prevent="submit">
    <label>Name <input v-model="name" required maxlength="80" /></label>
    <label>
      Carrier
      <select v-model="carrier">
        <option v-for="option in CARRIERS" :key="option">{{ option }}</option>
      </select>
    </label>
    <label>Shelf <input v-model="shelf" required pattern="[A-F][1-9]" placeholder="B4" /></label>
    <button type="submit" :disabled="busy">Put on the shelf</button>
  </form>
</template>
