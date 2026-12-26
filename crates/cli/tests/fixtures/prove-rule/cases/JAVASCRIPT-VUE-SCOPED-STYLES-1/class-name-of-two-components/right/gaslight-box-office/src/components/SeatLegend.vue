<script setup lang="ts">
const areas = [
  { name: "Stalls", tint: "#8c1c2b" },
  { name: "Dress circle", tint: "#c58b2a" },
  { name: "Balcony", tint: "#4c6a5d" },
];
</script>

<template>
  <aside>
    <ul class="list">
      <li v-for="area in areas" :key="area.name" class="item">
        <span class="dot" :style="{ background: area.tint }" aria-hidden="true"></span>
        <span class="label">{{ area.name }}</span>
      </li>
    </ul>
  </aside>
</template>

<style scoped>
.list {
  display: flex;
  gap: 1.5rem;
  margin: 0 1.5rem;
  padding: 0;
  list-style: none;
}

.item {
  display: flex;
  align-items: center;
  gap: 0.5rem;
}

.dot {
  width: 0.9rem;
  height: 0.9rem;
  border-radius: 50%;
}

.label {
  font-size: 0.9rem;
}
</style>
