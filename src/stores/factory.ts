import { defineStore } from 'pinia';
import { ref } from 'vue';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import type { TelemetryData, AgentEvent } from '../types/factory';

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

export interface RunnerLogPayload {
  stream: 'stdout' | 'stderr' | 'system';
  line: string;
}

export interface RunnerStatusPayload {
  isRunning: boolean;
  mode: string | null;
  exitCode: number | null;
}

export interface GitDiffPayload {
  branch: string;
  diff: string;
  filesChanged: number;
  stashCount: number;
}

export const useFactoryStore = defineStore('factory', () => {
  const projectPath = ref<string | null>(null);
  const specs = ref<string[]>([]);
  const selectedSpec = ref<string | null>(null);
  const planContent = ref<string>('');
  const isRunning = ref(false);
  const activeMode = ref<string | null>(null);
  const logs = ref<RunnerLogPayload[]>([]);
  const lastError = ref<string | null>(null);

  const gitInfo = ref<GitDiffPayload>({
    branch: '',
    diff: '',
    filesChanged: 0,
    stashCount: 0,
  });

  const telemetry = ref<TelemetryData>({
    online: false,
    tokensPerSecond: 0,
    contextUsed: 0,
    contextMax: 32768,
    activeModel: 'idle',
  });

  const events = ref<AgentEvent[]>([]);

  async function selectProject(path: string) {
    lastError.value = null;
    specs.value = await invoke<string[]>('set_project_path', { path });
    projectPath.value = path;
    selectedSpec.value = specs.value[0] ?? null;
    planContent.value = await invoke<string>('read_plan');
    await refreshGitDiff();
  }

  async function refreshPlan() {
    if (!projectPath.value) return;
    planContent.value = await invoke<string>('read_plan');
  }

  async function savePlan() {
    if (!projectPath.value) return;
    await invoke('write_plan', { content: planContent.value });
  }

  async function refreshGitDiff() {
    if (!projectPath.value) return;
    try {
      gitInfo.value = await invoke<GitDiffPayload>('get_git_diff');
    } catch {
      // Ignore si pas encore de commit ou branche develop absente
    }
  }

  async function startRun(mode: 'plan' | 'run' | 'resume') {
    lastError.value = null;
    try {
      await invoke('run_factory', { mode, specFile: selectedSpec.value });
    } catch (err) {
      lastError.value = String(err);
    }
  }

  async function stopRun() {
    try {
      await invoke('stop_factory');
    } catch (err) {
      lastError.value = String(err);
    }
  }

  function clearLogs() {
    logs.value = [];
  }

  async function initListeners() {
    await listen<OpenCodeSyncPayload>('opencode-sync', (event) => {
      events.value = event.payload.events;
      telemetry.value.contextUsed = event.payload.tokens.contextUsed;
    });

    await listen<{ online: boolean; tokensPerSecond: number; activeModel: string }>(
      'minisforum-telemetry',
      (event) => {
        telemetry.value.online = event.payload.online;
        telemetry.value.tokensPerSecond = event.payload.tokensPerSecond;
        telemetry.value.activeModel = event.payload.activeModel as TelemetryData['activeModel'];
      }
    );

    await listen<RunnerLogPayload>('runner-log', (event) => {
      logs.value.push(event.payload);
      if (logs.value.length > 300) {
        logs.value.splice(0, logs.value.length - 300);
      }
    });

    await listen<RunnerStatusPayload>('runner-status', (event) => {
      isRunning.value = event.payload.isRunning;
      activeMode.value = event.payload.mode;
      if (!event.payload.isRunning) {
        refreshPlan();
        refreshGitDiff();
      }
    });
  }

  return {
    projectPath,
    specs,
    selectedSpec,
    planContent,
    isRunning,
    activeMode,
    logs,
    lastError,
    gitInfo,
    telemetry,
    events,
    selectProject,
    refreshPlan,
    savePlan,
    refreshGitDiff,
    startRun,
    stopRun,
    clearLogs,
    initListeners,
  };
});
