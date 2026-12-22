<script setup lang="ts">
const quantity = defineModel<number>({ required: true });
defineProps<{ product: { name: string } }>();

function add() {
  quantity.value += 1;
}
</script>

<template>
  <p>{{ product.name }}</p>
  <button type="button" @click="add">{{ quantity }}</button>
</template>
