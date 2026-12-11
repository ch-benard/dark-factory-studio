import { defineStore } from 'pinia';
import { ref } from 'vue';
import { invoke } from '@tauri-apps/api/core';
import type { TelemetryData, AgentEvent } from '../types/factory';
import { listen } from '@tauri-apps/api/event';

export interface OpenCodeSyncPayload {
  events: AgentEvent[];
  tokens: {
    inputTokens: number;
    cacheReadTokens: number;
    outputTokens: number;
    contextUsed: number;
  };
  dbConnected: boolean;
}

async function initListeners() {
  await listen<OpenCodeSyncPayload>('opencode-sync', (event) => {
    events.value = event.payload.events;
    telemetry.value.contextUsed = event.payload.tokens.contextUsed;
  });
}

export const useFactoryStore = defineStore('factory', () => {
  const projectPath = ref<string | null>(null);
  const specs = ref<string[]>([]);
  const selectedSpec = ref<string | null>(null);
  const planContent = ref<string>('');
  const isRunning = ref(false);

  const telemetry = ref<TelemetryData>({
    online: false,
    tokensPerSecond: 0,
    contextUsed: 0,
    contextMax: 32768,
    activeModel: 'idle',
  });

  const events = ref<AgentEvent[]>([]);

  async function selectProject(path: string) {
    specs.value = await invoke<string[]>('set_project_path', { path });
    projectPath.value = path;
    planContent.value = await invoke<string>('read_plan');
  }

  return {
    projectPath,
    specs,
    selectedSpec,
    planContent,
    isRunning,
    telemetry,
    events,
    selectProject,
  };
});
