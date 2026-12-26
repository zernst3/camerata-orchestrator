<script lang="ts">
import { defineComponent, type PropType } from 'vue';

import type { Parcel } from '../parcels';

export default defineComponent({
  props: { parcel: { type: Object as PropType<Parcel>, required: true }, busy: Boolean },
  emits: ['collected', 'close'],
  data: () => ({ code: '' }),
});
</script>

<template>
  <section>
    <h2>Shelf {{ parcel.shelf }}, {{ parcel.name }}</h2>
    <form @submit.prevent="$emit('collected', code)">
      <label>
        Code on the slip
        <input v-model.trim="code" required inputmode="numeric" pattern="\d{6}" />
      </label>
      <button type="submit" :disabled="busy">Give out</button>
      <button type="button" @click="$emit('close')">Close</button>
    </form>
  </section>
</template>

<style scoped>
section {
  background: #f6f1e4;
  padding: 1rem;
}
</style>
