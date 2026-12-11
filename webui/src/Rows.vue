<script setup lang="ts">
import { Plus, Minus } from "@lucide/vue";
defineProps<{ rows: string[][] }>();
</script>
<template>
  <div v-for="(pair, i) in rows" :key="i" class="line">
    <div class="grow">
      <input
        v-model="pair[0]"
        placeholder="属性名"
        aria-label="属性名"
        spellcheck="false"
      /><textarea
        v-model="pair[1]"
        rows="1"
        placeholder="值（字符串）"
        aria-label="属性值"
        spellcheck="false"
      />
    </div>
    <button
      class="icon danger"
      aria-label="删除属性"
      @click="rows.splice(i, 1)"
    >
      <Minus />
    </button>
  </div>
  <button class="line accent" @click="rows.push(['', ''])">
    <Plus />添加键值对
  </button>
</template>
