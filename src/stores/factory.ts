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
  debugError?: string | null;
  computedTps?: number;
  activeModel?: string;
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

export interface SubagentToolCall {
  id: string;
  tool: string;
  status: 'running' | 'completed' | 'error';
  summary: string;
  outputPreview: string | null;
}

export interface SessionInspection {
  sessionId: string;
  agentName: string;
  title: string;
  verdict: 'VALIDÉ' | 'À CORRIGER' | null;
  finalMessage: string;
  modifiedFiles: string[];
  toolCalls: SubagentToolCall[];
}

export const useFactoryStore = defineStore('factory', () => {
  const projectPath = ref<string | null>(null);
  const specs = ref<string[]>([]);
  const selectedSpec = ref<string | null>(null);
  const planContent = ref<string>('');
  const isRunning = ref(false);
  const activeMode = ref<string | null>(null);
  const logs = ref<RunnerLogPayload[]>([]);
  const dbDebugError = ref<string | null>(null);
  const customPrompt = ref<string>('');

  const inspectedSession = ref<SessionInspection | null>(null);
  const isInspecting = ref(false);

  const gitInfo = ref<GitDiffPayload>({
    branch: '—',
    diff: '',
    filesChanged: 0,
    stashCount: 0,
  });

  const telemetry = ref<TelemetryData>({
    online: false,
    gpuTps: 0,
    sessionAvgTps: 0,
    contextUsed: 0,
    contextMax: 32768,
    activeModel: 'idle',
    engine: null,
  });

  const events = ref<AgentEvent[]>([]);
  let gitPollTimer: ReturnType<typeof setInterval> | null = null;

  async function refreshGit() {
    if (!projectPath.value) return;
    try {
      gitInfo.value = await invoke<GitDiffPayload>('get_git_diff');
    } catch {
      // Ignore les erreurs transitoires pendant un commit
    }
  }

  async function selectProject(path: string) {
    specs.value = await invoke<string[]>('set_project_path', { path });
    projectPath.value = path;
    selectedSpec.value = specs.value[0] ?? null;
    planContent.value = await invoke<string>('read_plan');
    inspectedSession.value = null;
    await refreshGit();

    if (gitPollTimer) clearInterval(gitPollTimer);
    gitPollTimer = setInterval(refreshGit, 5000);
  }

  async function savePlan() {
    if (!projectPath.value) return;
    await invoke('write_plan', { content: planContent.value });
  }

  function formatInvokeError(err: unknown): string {
    if (err instanceof Error) return err.message;
    if (typeof err === 'string') return err;
    try {
      return JSON.stringify(err);
    } catch {
      return String(err);
    }
  }

  async function startRun(mode: 'plan' | 'run' | 'resume') {
    logs.value = [];
    inspectedSession.value = null;
    try {
      await invoke('run_factory', {
        mode,
        specFile: selectedSpec.value,
        customPrompt: null,
      });
    } catch (err) {
      logs.value.push({ stream: 'stderr', line: formatInvokeError(err) });
    }
  }

  async function sendCustomPrompt(overrideText?: string) {
    const promptToSend = (overrideText ?? customPrompt.value).trim();
    if (!promptToSend) return;

    logs.value = [];
    inspectedSession.value = null;
    try {
      await invoke('run_factory', {
        mode: 'custom',
        specFile: selectedSpec.value,
        customPrompt: promptToSend,
      });
      if (!overrideText) {
        customPrompt.value = '';
      }
    } catch (err) {
      logs.value.push({ stream: 'stderr', line: formatInvokeError(err) });
    }
  }

  async function stopRun() {
    try {
      await invoke('stop_factory');
    } catch (err) {
      logs.value.push({ stream: 'stderr', line: String(err) });
    }
  }

  async function inspectAgentSession(sessionId: string) {
    isInspecting.value = true;
    try {
      inspectedSession.value = await invoke<SessionInspection>('inspect_session', { sessionId });
    } catch (err) {
      logs.value.push({ stream: 'stderr', line: `Inspection impossible : ${String(err)}` });
    } finally {
      isInspecting.value = false;
    }
  }

  function closeInspection() {
    inspectedSession.value = null;
  }

  async function initListeners() {
    await listen<OpenCodeSyncPayload>('opencode-sync', (event) => {
      events.value = event.payload.events;
      telemetry.value.contextUsed = event.payload.tokens.contextUsed;
      dbDebugError.value = event.payload.debugError ?? null;

      if ((event.payload.computedTps ?? 0) > 0) {
        telemetry.value.sessionAvgTps = event.payload.computedTps!;
      }
      if (telemetry.value.activeModel === 'idle' && event.payload.activeModel) {
        telemetry.value.activeModel = event.payload.activeModel;
      }
    });

    await listen<{
      online: boolean;
      tokensPerSecond: number;
      activeModel: string;
      engine?: string | null;
    }>(
      'minisforum-telemetry',
      (event) => {
        telemetry.value.online = event.payload.online;
        telemetry.value.gpuTps = event.payload.tokensPerSecond;
        telemetry.value.engine = event.payload.engine ?? null;
        if (event.payload.activeModel && event.payload.activeModel !== 'idle') {
          telemetry.value.activeModel = event.payload.activeModel;
        }
      }
    );

    await listen<RunnerLogPayload>('runner-log', (event) => {
      logs.value.push(event.payload);
      if (logs.value.length > 300) {
        logs.value.shift();
      }
    });

    await listen<RunnerStatusPayload>('runner-status', async (event) => {
      isRunning.value = event.payload.isRunning;
      activeMode.value = event.payload.mode;
      if (!event.payload.isRunning && projectPath.value) {
        planContent.value = await invoke<string>('read_plan');
        await refreshGit();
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
    dbDebugError,
    customPrompt,
    gitInfo,
    telemetry,
    events,
    inspectedSession,
    isInspecting,
    selectProject,
    savePlan,
    startRun,
    sendCustomPrompt,
    stopRun,
    refreshGit,
    inspectAgentSession,
    closeInspection,
    initListeners,
  };
});
