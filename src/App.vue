<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch, nextTick } from 'vue';
import { open } from '@tauri-apps/plugin-dialog';
import {
  Cpu, Play, Square, RotateCcw, FolderOpen,
  FileText, GitBranch, Activity, Sparkles,
  Save, Terminal, Trash2, AlertCircle, RefreshCw, ShieldCheck
} from '@lucide/vue';
import { useFactoryStore } from './stores/factory';

const store = useFactoryStore();
const isSavingPlan = ref(false);
const logContainer = ref<HTMLElement | null>(null);
let pollTimer: number | null = null;

onMounted(() => {
  store.initListeners();
  pollTimer = window.setInterval(() => {
    if (store.projectPath) {
      store.refreshGitDiff();
    }
  }, 5000);
});

onUnmounted(() => {
  if (pollTimer !== null) {
    clearInterval(pollTimer);
  }
});

watch(
  () => store.logs.length,
  async () => {
    await nextTick();
    if (logContainer.value) {
      logContainer.value.scrollTop = logContainer.value.scrollHeight;
    }
  }
);

const contextPercent = computed(() =>
  Math.min(100, Math.round((store.telemetry.contextUsed / store.telemetry.contextMax) * 100))
);

const diffLines = computed(() => {
  if (!store.gitInfo.diff) return [];
  return store.gitInfo.diff.split('');
});

function lineClass(line: string): string {
  if (line.startsWith('+++') || line.startsWith('---') || line.startsWith('diff --git')) {
    return 'text-zinc-400 font-semibold';
  }
  if (line.startsWith('@@')) {
    return 'text-cyan-400 bg-cyan-950/30';
  }
  if (line.startsWith('+')) {
    return 'text-emerald-300 bg-emerald-950/30';
  }
  if (line.startsWith('-')) {
    return 'text-rose-300 bg-rose-950/30';
  }
  return 'text-zinc-400';
}

async function pickRepository() {
  const selected = await open({ directory: true, multiple: false });
  if (typeof selected === 'string') {
    await store.selectProject(selected);
  }
}

async function handleSavePlan() {
  isSavingPlan.value = true;
  try {
    await store.savePlan();
  } finally {
    setTimeout(() => {
      isSavingPlan.value = false;
    }, 400);
  }
}
</script>

<template>
  <div class="h-screen w-screen bg-zinc-950 text-zinc-100 flex flex-col overflow-hidden font-sans select-none">

    <!-- TOPBAR : Télémétrie MinisForum & Contexte -->
    <header class="h-12 border-b border-zinc-800/80 bg-zinc-900/60 backdrop-blur px-4 flex items-center justify-between shrink-0">
      <div class="flex items-center gap-3">
        <div class="flex items-center gap-2 text-cyan-400 font-semibold tracking-tight">
          <Sparkles class="w-4 h-4" />
          <span>DARK FACTORY STUDIO</span>
        </div>
        <button
          @click="pickRepository"
          class="flex items-center gap-1.5 text-xs bg-zinc-800 hover:bg-zinc-700 text-zinc-300 px-2.5 py-1 rounded border border-zinc-700 transition cursor-pointer"
        >
          <FolderOpen class="w-3.5 h-3.5 text-cyan-400" />
          <span class="truncate max-w-64">{{ store.projectPath || 'Ouvrir un dépôt...' }}</span>
        </button>

        <span
          v-if="store.gitInfo.branch"
          class="flex items-center gap-1 text-xs font-mono bg-zinc-900 text-emerald-400 border border-zinc-800 px-2 py-0.5 rounded"
        >
          <GitBranch class="w-3 h-3" />
          {{ store.gitInfo.branch }}
        </span>
      </div>

      <!-- Métriques Inférence (192.168.1.133) -->
      <div class="flex items-center gap-5 text-xs">
        <div
          v-if="store.projectPath"
          class="flex items-center gap-1.5 text-zinc-400"
          title="Nombre de stashs Git détectés (protégés)"
        >
          <ShieldCheck class="w-3.5 h-3.5 text-emerald-400" />
          <span>Stashs : {{ store.gitInfo.stashCount }}</span>
        </div>

        <div class="flex items-center gap-2">
          <span
            class="w-2 h-2 rounded-full"
            :class="store.telemetry.online ? 'bg-emerald-400 shadow-[0_0_8px_#34d399]' : 'bg-rose-500'"
          />
          <span class="text-zinc-400">MinisForum</span>
          <span class="font-mono text-zinc-200">{{ store.telemetry.tokensPerSecond }} tok/s</span>
        </div>

        <!-- Jauge Fenêtre de Contexte 32k -->
        <div class="flex items-center gap-2">
          <Cpu class="w-3.5 h-3.5 text-violet-400" />
          <div class="w-28 h-1.5 bg-zinc-800 rounded-full overflow-hidden">
            <div
              class="h-full transition-all duration-300"
              :class="contextPercent > 80 ? 'bg-amber-400' : 'bg-violet-500'"
              :style="{ width: `${contextPercent}%` }"
            />
          </div>
          <span class="font-mono text-zinc-400">{{ contextPercent }}%</span>
        </div>
      </div>
    </header>

    <!-- Bandeau d'erreur éventuelle -->
    <div
      v-if="store.lastError"
      class="bg-rose-950/80 border-b border-rose-800 px-4 py-1.5 text-xs text-rose-200 flex items-center justify-between"
    >
      <div class="flex items-center gap-2">
        <AlertCircle class="w-3.5 h-3.5 text-rose-400 shrink-0" />
        <span>{{ store.lastError }}</span>
      </div>
      <button @click="store.lastError = null" class="text-rose-400 hover:text-rose-200 text-xs">Fermer</button>
    </div>

    <!-- WORKSPACE 3 COLONNES -->
    <main class="flex-1 grid grid-cols-12 overflow-hidden">

      <!-- PANNEAU GAUCHE : Specs & Contrat PLAN.md (3 cols) -->
      <section class="col-span-3 border-r border-zinc-800/80 flex flex-col bg-zinc-900/20 overflow-hidden">
        <div class="p-3 border-b border-zinc-800/80 flex items-center justify-between">
          <span class="text-xs font-semibold uppercase tracking-wider text-zinc-400">Spécifications</span>
          <span class="text-xs font-mono text-zinc-500">{{ store.specs.length }}</span>
        </div>

        <div class="max-h-44 overflow-y-auto p-2 space-y-1 border-b border-zinc-800/80">
          <div v-if="store.specs.length === 0" class="text-xs text-zinc-500 px-2 py-3 text-center">
            Aucune spec trouvée dans specs/
          </div>
          <button
            v-for="spec in store.specs"
            :key="spec"
            @click="store.selectedSpec = spec"
            class="w-full flex items-center gap-2 px-2.5 py-1.5 rounded text-xs text-left transition cursor-pointer"
            :class="store.selectedSpec === spec ? 'bg-cyan-500/15 text-cyan-300 border border-cyan-500/30' : 'text-zinc-400 hover:bg-zinc-800/60'"
          >
            <FileText class="w-3.5 h-3.5 shrink-0" />
            <span class="truncate">{{ spec }}</span>
          </button>
        </div>

        <!-- Contrôles d'orchestration -->
        <div class="p-2.5 border-b border-zinc-800/80 grid grid-cols-3 gap-1.5">
          <button
            @click="store.startRun('plan')"
            :disabled="!store.projectPath || !store.selectedSpec || store.isRunning"
            class="flex items-center justify-center gap-1 bg-zinc-800 hover:bg-zinc-700 disabled:opacity-40 text-xs py-1.5 rounded font-medium transition cursor-pointer"
          >
            <Play class="w-3 h-3 text-cyan-400" /> Plan
          </button>
          <button
            @click="store.startRun('run')"
            :disabled="!store.projectPath || !store.selectedSpec || store.isRunning"
            class="flex items-center justify-center gap-1 bg-cyan-600 hover:bg-cyan-500 disabled:opacity-40 text-white text-xs py-1.5 rounded font-medium transition cursor-pointer"
          >
            <Play class="w-3 h-3" /> Run
          </button>
          <button
            @click="store.startRun('resume')"
            :disabled="!store.projectPath || store.isRunning"
            class="flex items-center justify-center gap-1 bg-zinc-800 hover:bg-zinc-700 disabled:opacity-40 text-xs py-1.5 rounded font-medium transition cursor-pointer"
          >
            <RotateCcw class="w-3 h-3 text-violet-400" /> Resume
          </button>
        </div>

        <!-- Éditeur PLAN.md -->
        <div class="flex-1 flex flex-col p-3 overflow-hidden">
          <div class="flex items-center justify-between mb-2">
            <span class="text-xs font-semibold uppercase tracking-wider text-zinc-400">Contrat PLAN.md</span>
            <button
              @click="handleSavePlan"
              :disabled="!store.projectPath"
              class="flex items-center gap-1 text-xs bg-zinc-800 hover:bg-zinc-700 disabled:opacity-40 text-zinc-200 px-2 py-0.5 rounded border border-zinc-700 transition cursor-pointer"
            >
              <Save class="w-3 h-3 text-emerald-400" />
              <span>{{ isSavingPlan ? 'Enregistré' : 'Sauver' }}</span>
            </button>
          </div>
          <textarea
            v-model="store.planContent"
            placeholder="En attente de génération du contrat..."
            class="flex-1 w-full bg-zinc-950 border border-zinc-800 rounded p-2.5 text-xs font-mono text-zinc-300 resize-none focus:outline-none focus:border-cyan-500/50 select-text"
          />
        </div>
      </section>

      <!-- PANNEAU CENTRAL : Flux Multi-Agents + Console CLI (5 cols) -->
      <section class="col-span-5 border-r border-zinc-800/80 flex flex-col overflow-hidden">
        <div class="p-3 border-b border-zinc-800/80 flex items-center justify-between">
          <div class="flex items-center gap-2">
            <Activity class="w-4 h-4 text-cyan-400" />
            <span class="text-xs font-semibold uppercase tracking-wider text-zinc-400">
              Orchestration & Agents
            </span>
            <span
              v-if="store.isRunning"
              class="text-[11px] font-mono bg-cyan-500/15 text-cyan-300 border border-cyan-500/30 px-1.5 py-0.5 rounded uppercase"
            >
              {{ store.activeMode }}
            </span>
          </div>
          <button
            v-if="store.isRunning"
            @click="store.stopRun()"
            class="flex items-center gap-1 text-xs bg-rose-500/20 hover:bg-rose-500/30 text-rose-400 border border-rose-500/30 px-2.5 py-0.5 rounded transition cursor-pointer"
          >
            <Square class="w-3 h-3" /> Stop
          </button>
        </div>

        <!-- Timeline SQLite des sous-agents -->
        <div class="flex-1 p-3 overflow-y-auto space-y-2">
          <div v-if="store.events.length === 0" class="text-xs text-zinc-500 text-center mt-10">
            Sélectionnez un dépôt et lancez une session pour observer les délégations d'agents en temps réel.
          </div>

          <div
            v-for="ev in store.events"
            :key="ev.id"
            class="p-2.5 rounded bg-zinc-900/70 border border-zinc-800/80 flex items-center justify-between text-xs"
          >
            <div class="flex items-center gap-2.5 min-w-0">
              <span
                class="w-2 h-2 rounded-full shrink-0"
                :class="{
                  'bg-cyan-400 animate-pulse': ev.status === 'running',
                  'bg-emerald-400': ev.status === 'completed',
                  'bg-rose-500': ev.status === 'error'
                }"
              />
              <span class="font-mono text-cyan-300 shrink-0">@{{ ev.agent }}</span>
              <span class="text-zinc-300 truncate">{{ ev.action }}</span>
            </div>
          </div>
        </div>

        <!-- Console de sortie OpenCode (stdout / stderr) -->
        <div class="h-48 border-t border-zinc-800/80 bg-zinc-950 flex flex-col">
          <div class="px-3 py-1.5 border-b border-zinc-800/60 flex items-center justify-between">
            <div class="flex items-center gap-1.5 text-[11px] font-semibold uppercase tracking-wider text-zinc-400">
              <Terminal class="w-3.5 h-3.5 text-zinc-500" />
              <span>Logs OpenCode</span>
            </div>
            <button
              @click="store.clearLogs()"
              class="text-zinc-500 hover:text-zinc-300 transition cursor-pointer"
              title="Vider les logs"
            >
              <Trash2 class="w-3.5 h-3.5" />
            </button>
          </div>
          <div ref="logContainer" class="flex-1 p-2.5 overflow-y-auto font-mono text-[11px] space-y-1 select-text">
            <div v-if="store.logs.length === 0" class="text-zinc-600">
              Prêt. En attente de sortie CLI...
            </div>
            <div
              v-for="(log, idx) in store.logs"
              :key="idx"
              class="leading-relaxed break-all"
              :class="{
                'text-zinc-300': log.stream === 'stdout',
                'text-rose-400': log.stream === 'stderr',
                'text-cyan-400': log.stream === 'system'
              }"
            >
              {{ log.line }}
            </div>
          </div>
        </div>
      </section>

      <!-- PANNEAU DROIT : Diff Git develop...HEAD (4 cols) -->
      <section class="col-span-4 flex flex-col bg-zinc-900/10 overflow-hidden">
        <div class="p-3 border-b border-zinc-800/80 flex items-center justify-between">
          <div class="flex items-center gap-2">
            <GitBranch class="w-4 h-4 text-emerald-400" />
            <span class="text-xs font-semibold uppercase tracking-wider text-zinc-400">Diff vs develop</span>
            <span
              v-if="store.gitInfo.filesChanged > 0"
              class="text-[11px] font-mono bg-zinc-800 text-zinc-300 px-1.5 py-0.5 rounded"
            >
              {{ store.gitInfo.filesChanged }} fichier(s)
            </span>
          </div>
          <button
            @click="store.refreshGitDiff()"
            :disabled="!store.projectPath"
            class="text-zinc-400 hover:text-zinc-200 disabled:opacity-40 transition cursor-pointer"
            title="Rafraîchir le diff Git"
          >
            <RefreshCw class="w-3.5 h-3.5" />
          </button>
        </div>

        <div class="flex-1 p-3 overflow-auto font-mono text-[11px] select-text">
          <div v-if="diffLines.length === 0" class="text-zinc-500 text-center mt-10 font-sans text-xs">
            Aucun changement détecté par rapport à develop.
          </div>
          <div v-else class="space-y-0.5">
            <div
              v-for="(line, i) in diffLines"
              :key="i"
              class="px-1.5 py-0.5 rounded-xs whitespace-pre"
              :class="lineClass(line)"
            >
              {{ line }}
            </div>
          </div>
        </div>
      </section>

    </main>
  </div>
</template>
