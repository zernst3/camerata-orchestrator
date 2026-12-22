<script setup lang="ts">
import { computed } from "vue";

type Item = { id: string; price: number; tags: string[] };
const props = defineProps<{ items: Item[] }>();

const total = computed(() => props.items.reduce((sum, item) => sum + item.price, 0));

function shortTags(item: Item) {
  return item.tags.filter((tag) => tag.length < 12);
}
</script>

<template>
  <p>{{ total }}</p>
  <ul v-for="item in items" :key="item.id">
    <li v-for="tag in shortTags(item)" :key="tag">{{ tag }}</li>
  </ul>
</template>
