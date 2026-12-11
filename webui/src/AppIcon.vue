<script setup lang="ts">
import { ref } from "vue";
import {
  CloudSun,
  Camera,
  CalendarDays,
  Images,
  Languages,
  Boxes,
} from "@lucide/vue";
import { validPackage } from "./config";
defineProps<{ id: string }>();
const failed = ref(false);
const icons: Record<string, typeof Camera> = {
  daemonapp: CloudSun,
  camera: Camera,
  calendar: CalendarDays,
  gallery3d: Images,
  airviewdictionary: Languages,
};
</script>
<template>
  <span class="appicon" :class="id.split('.').pop()">
    <img
      v-if="!failed && validPackage(id)"
      loading="lazy"
      :src="'ksu://icon/' + id"
      alt=""
      @error="failed = true"
    />
    <component v-else :is="icons[id.split('.').pop()!] || Boxes" />
  </span>
</template>
