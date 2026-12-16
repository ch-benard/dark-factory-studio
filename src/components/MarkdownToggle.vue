<script setup lang="ts">
export type ViewMode = 'raw' | 'md';

const mode = defineModel<ViewMode>({ required: true });
</script>

<template>
  <div
    role="group"
    aria-label="Mode d'affichage"
    class="inline-flex items-center rounded bg-zinc-950 border border-zinc-800 p-0.5 text-[11px] font-mono shrink-0"
  >
    <button
      type="button"
      @click="mode = 'raw'"
      :aria-pressed="mode === 'raw'"
      class="px-1.5 py-0.5 rounded transition cursor-pointer"
      :class="mode === 'raw' ? 'bg-cyan-500/20 text-cyan-300 font-semibold' : 'text-zinc-500 hover:text-zinc-300'"
    >
      Raw
    </button>
    <button
      type="button"
      @click="mode = 'md'"
      :aria-pressed="mode === 'md'"
      class="px-1.5 py-0.5 rounded transition cursor-pointer"
      :class="mode === 'md' ? 'bg-cyan-500/20 text-cyan-300 font-semibold' : 'text-zinc-500 hover:text-zinc-300'"
    >
      MD
    </button>
  </div>
</template>
