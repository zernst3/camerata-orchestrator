<script setup lang="ts">
const quantity = defineModel<number>({ required: true });
const props = defineProps<{ product: { name: string; reserved: number } }>();

function add() {
  quantity.value += 1;
  props.product.reserved += 1;
}
</script>

<template>
  <p>{{ product.name }}</p>
  <button type="button" @click="add">{{ quantity }}</button>
</template>
