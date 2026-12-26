<script setup lang="ts">
const member = useMember();
</script>

<template>
  <main>
    <h1>Your membership</h1>
    <dl v-if="member">
      <dt>Number</dt>
      <dd>{{ member.membershipNumber }}</dd>
      <dt>Email</dt>
      <dd>{{ member.email }}</dd>
      <dt>Phone</dt>
      <dd>{{ member.phone }}</dd>
    </dl>
    <p v-else>Sign in at the front desk's tablet or with the link in your welcome email.</p>
  </main>
</template>
