<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';

import CollectParcel from './components/CollectParcel.vue';
import NewParcelForm, { CARRIERS } from './components/NewParcelForm.vue';
import ParcelRow from './components/ParcelRow.vue';
import { addParcel, handOut, waitingParcels, type NewParcel, type Parcel } from './parcels';

const parcels = ref<Parcel[]>([]);
const carrier = ref('');
const collecting = ref<Parcel | null>(null);
const busy = ref(false);
/** Counts the parcels put on a shelf, so that each one starts with an empty form. */
const added = ref(0);
const notice = ref('');

const shown = computed(() =>
  parcels.value.filter((parcel) => !carrier.value || parcel.carrier === carrier.value),
);

onMounted(async () => {
  try {
    parcels.value = await waitingParcels();
  } catch {
    notice.value = 'The parcels could not be loaded. Please reload the page.';
  }
});

async function add(parcel: NewParcel) {
  busy.value = true;
  notice.value = '';
  try {
    parcels.value.push(await addParcel(parcel));
    added.value += 1;
  } catch {
    notice.value = `The parcel for ${parcel.name} could not be saved.`;
  } finally {
    busy.value = false;
  }
}

async function collect(parcel: Parcel, code: string) {
  busy.value = true;
  notice.value = '';
  try {
    if (await handOut(parcel.id, code)) {
      parcels.value = parcels.value.filter((other) => other.id !== parcel.id);
      if (collecting.value?.id === parcel.id) {
        collecting.value = null;
      }
    } else {
      notice.value = 'This code belongs to another parcel.';
    }
  } catch {
    notice.value = 'The parcel could not be given out. Please try again.';
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <main>
    <h1>Parcels at Bramble Stores</h1>
    <p v-if="notice" role="alert">{{ notice }}</p>

    <NewParcelForm :key="added" :busy="busy" @add="add" />

    <label>
      Carrier
      <select v-model="carrier">
        <option value="">All</option>
        <option v-for="name in CARRIERS" :key="name">{{ name }}</option>
      </select>
    </label>

    <ul>
      <ParcelRow
        v-for="parcel in shown"
        :key="parcel.id"
        :parcel="parcel"
        @collect="collecting = parcel"
      />
    </ul>

    <CollectParcel
      v-if="collecting"
      :key="collecting.id"
      :parcel="collecting"
      :busy="busy"
      @collected="collect(collecting, $event)"
      @close="collecting = null"
    />
  </main>
</template>
