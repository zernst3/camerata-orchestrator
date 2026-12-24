<script setup lang="ts">
type Item = { id: string; price: number; tags: string[] };
const props = defineProps<{ items: Item[] }>();

function total() {
  return props.items.reduce((sum, item) => sum + item.price, 0);
}

function shortTags(item: Item) {
  return item.tags.filter((tag) => tag.length < 12);
}
</script>

<template>
  <p>{{ total() }}</p>
  <ul v-for="item in items" :key="item.id">
    <li v-for="tag in shortTags(item)" :key="tag">{{ tag }}</li>
  </ul>
</template>
