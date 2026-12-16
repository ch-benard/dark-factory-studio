<script setup lang="ts">
import { computed } from 'vue';
import { Marked } from 'marked';
import DOMPurify from 'dompurify';
import { openUrl } from '@tauri-apps/plugin-opener';

const props = defineProps<{
  content: string;
  placeholder?: string;
}>();

const marked = new Marked({
  gfm: true,
  breaks: true,
});

const hasContent = computed(() => props.content.trim().length > 0);

const renderedHtml = computed(() => {
  if (!hasContent.value) return '';
  const raw = marked.parse(props.content, { async: false });
  return DOMPurify.sanitize(raw);
});

function handleClick(event: MouseEvent) {
  const target = event.target as HTMLElement | null;
  const link = target?.closest('a');
  if (!link) return;

  const href = link.getAttribute('href');
  if (!href) return;

  event.preventDefault();
  if (/^https?:\/\//i.test(href)) {
    openUrl(href).catch(() => {
      window.open(href, '_blank', 'noopener,noreferrer');
    });
  }
}
</script>

<template>
  <div @click="handleClick">
    <div v-if="hasContent" class="markdown-body" v-html="renderedHtml" />
    <p v-else-if="placeholder" class="text-xs text-zinc-600 italic">
      {{ placeholder }}
    </p>
  </div>
</template>
