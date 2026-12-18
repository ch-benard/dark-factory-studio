<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, shallowRef, watch } from 'vue';
import { open } from '@tauri-apps/plugin-dialog';
import { check, type Update } from '@tauri-apps/plugin-updater';
import { relaunch } from '@tauri-apps/plugin-process';
import { getVersion } from '@tauri-apps/api/app';
import {
  Cpu,
  Play,
  Square,
  RotateCcw,
  FolderOpen,
  FileText,
  GitBranch,
  Activity,
  Sparkles,
  Save,
  Terminal,
  RefreshCw,
  X,
  CheckCircle2,
  AlertTriangle,
  FileCode2,
  Wrench,
  Send,
  Loader2,
} from '@lucide/vue';
import { useFactoryStore } from './stores/factory';
import MarkdownToggle, { type ViewMode } from './components/MarkdownToggle.vue';
import MarkdownView from './components/MarkdownView.vue';

const store = useFactoryStore();
const planSavedFeedback = ref(false);

const PLAN_VIEW_STORAGE_KEY = 'dfs:plan-view-mode';
const REPORT_VIEW_STORAGE_KEY = 'dfs:report-view-mode';

function loadViewMode(key: string, fallback: ViewMode): ViewMode {
  try {
    const stored = localStorage.getItem(key);
    if (stored === 'raw' || stored === 'md') return stored;
  } catch {
    // localStorage indisponible
  }
  return fallback;
}

const planViewMode = ref<ViewMode>(loadViewMode(PLAN_VIEW_STORAGE_KEY, 'raw'));
const reportViewMode = ref<ViewMode>(loadViewMode(REPORT_VIEW_STORAGE_KEY, 'raw'));

watch(planViewMode, (mode) => {
  try {
    localStorage.setItem(PLAN_VIEW_STORAGE_KEY, mode);
  } catch {
    // Ignore les erreurs de stockage
  }
});

watch(reportViewMode, (mode) => {
  try {
    localStorage.setItem(REPORT_VIEW_STORAGE_KEY, mode);
  } catch {
    // Ignore les erreurs de stockage
  }
});

// --- Version & mise à jour automatique ---
const appVersion = ref('');
type UpdateState = 'idle' | 'checking' | 'available' | 'downloading' | 'up-to-date' | 'error';
const updateState = ref<UpdateState>('idle');
const pendingUpdate = shallowRef<Update | null>(null);
const updateError = ref('');

function clearPendingUpdate() {
  const previous = pendingUpdate.value;
  pendingUpdate.value = null;
  if (previous) {
    previous.close().catch(() => {});
  }
}

onMounted(async () => {
  appVersion.value = await getVersion().catch(() => '');
  checkForUpdate();
});

onUnmounted(() => {
  clearPendingUpdate();
});

async function checkForUpdate() {
  updateState.value = 'checking';
  updateError.value = '';
  try {
    const update = await check();
    clearPendingUpdate();
    if (update) {
      pendingUpdate.value = update;
      updateState.value = 'available';
    } else {
      updateState.value = 'up-to-date';
    }
  } catch (err) {
    // Pas de réseau, endpoint non configuré, etc. : on reste discret
    console.error('[updater] Échec de vérification de mise à jour :', err);
    updateError.value = err instanceof Error ? err.message : String(err);
    updateState.value = 'error';
  }
}

async function installUpdate() {
  const update = pendingUpdate.value;
  if (!update) return;
  updateState.value = 'downloading';
  updateError.value = '';
  try {
    await update.downloadAndInstall();
    pendingUpdate.value = null;
    await relaunch();
  } catch (err) {
    console.error("[updater] Échec d'installation de la mise à jour :", err);
    updateError.value = err instanceof Error ? err.message : String(err);
    updateState.value = 'error';
  }
}

const rightTab = ref<'diff' | 'plan' | 'logs'>('diff');
const logsContainer = ref<HTMLElement | null>(null);

const quickPresets = [
  {
    label: 'Audit @code-reviewer',
    prompt:
      'Lis PLAN.md et AGENTS.md, puis demande un audit impartial à @code-reviewer basé sur PLAN.md et git diff develop...HEAD.',
  },
  {
    label: 'Corriger ESLint / Tests',
    prompt:
      'Lis PLAN.md et AGENTS.md. Corrige les erreurs/avertissements de lint et les tests en échec via les sous-agents compétents, puis vérifie avec @code-reviewer.',
  },
];

onMounted(() => {
  store.initListeners();
});

const updateLabel = computed(() => {
  switch (updateState.value) {
    case 'checking': return 'Vérification…';
    case 'up-to-date': return 'À jour';
    case 'error': return 'Mise à jour indisponible';
    case 'downloading': return 'Installation…';
    default: return '';
  }
});

const contextPercent = computed(() =>
  Math.min(100, Math.round((store.telemetry.contextUsed / store.telemetry.contextMax) * 100))
);

const diffLines = computed(() => {
  if (!store.gitInfo.diff) return [];
  return store.gitInfo.diff.split('\n');
});

// Phases du pipeline d'orchestration, déduites de l'état du run
const pipelinePhases = computed(() => {
  const mode = store.activeMode;
  const running = store.isRunning;
  const hasPlan = store.planContent.trim().length > 0;
  const hasDiff = store.gitInfo.filesChanged > 0;

  const specDone = !!store.selectedSpec;
  const planDone = mode === 'plan' ? running : hasPlan;
  const implDone = mode === 'run' ? running : hasDiff;
  const reviewDone = !running && (hasPlan || hasDiff);

  return [
    { label: 'Spec', done: specDone, active: running && mode === 'plan' && !hasPlan },
    { label: 'Plan', done: planDone, active: running && mode === 'plan' },
    { label: 'Implémentation', done: implDone, active: running && mode === 'run' },
    { label: 'Review', done: reviewDone, active: false },
  ];
});

watch(
  () => store.logs.length,
  async () => {
    if (rightTab.value !== 'logs') return;
    await nextTick();
    if (logsContainer.value) {
      logsContainer.value.scrollTop = logsContainer.value.scrollHeight;
    }
  }
);

async function pickRepository() {
  const selected = await open({ directory: true, multiple: false });
  if (typeof selected === 'string') {
    await store.selectProject(selected);
  }
}

async function handleSavePlan() {
  await store.savePlan();
  planSavedFeedback.value = true;
  setTimeout(() => {
    planSavedFeedback.value = false;
  }, 1800);
}

function applyPreset(promptText: string) {
  store.customPrompt = promptText;
}

function handlePromptKeydown(e: KeyboardEvent) {
  if ((e.ctrlKey || e.metaKey) && e.key === 'Enter') {
    e.preventDefault();
    if (!store.isRunning && store.projectPath && store.customPrompt.trim()) {
      store.sendCustomPrompt();
    }
  }
}

// Les horodatages OpenCode sont en millisecondes (epoch) ; on tolère aussi les secondes.
function formatTime(ts: number) {
  if (!ts) return '';
  const ms = ts < 1e12 ? ts * 1000 : ts;
  return new Date(ms).toLocaleTimeString('fr-CA', {
    hour: '2-digit',
    minute: '2-digit',
    second: '2-digit',
  });
}

// Tri décroissant : les actions les plus récentes en tête de liste.
const sortedEvents = computed(() =>
  [...store.events].sort((a, b) => b.timestamp - a.timestamp)
);

function lineClass(line: string) {
  if (line.startsWith('+++') || line.startsWith('---')) return 'text-zinc-400 font-semibold';
  if (line.startsWith('@@')) return 'text-violet-400 bg-violet-950/30';
  if (line.startsWith('+')) return 'text-emerald-400 bg-emerald-950/25';
  if (line.startsWith('-')) return 'text-rose-400 bg-rose-950/25';
  if (line.startsWith('diff --git')) return 'text-cyan-300 font-semibold mt-3 pt-2 border-t border-zinc-800';
  return 'text-zinc-400';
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
      </div>

      <!-- Métriques Inférence (MinisForum) -->
      <div class="flex items-center gap-5 text-xs">
        <div
          class="flex items-center gap-2"
          :title="store.telemetry.online
            ? `Moteur actif : ${store.telemetry.engine || 'MinisForum'}${store.telemetry.activeModel && store.telemetry.activeModel !== 'idle' ? ` (${store.telemetry.activeModel})` : ''}`
            : `Moteur ${store.telemetry.engine || 'MinisForum'} hors ligne ou modèle non chargé.`"
        >
          <span
            class="w-2 h-2 rounded-full"
            :class="store.telemetry.online ? 'bg-emerald-400 shadow-[0_0_8px_#34d399]' : 'bg-rose-500'"
          />
          <span class="text-zinc-400">
            MinisForum<span v-if="store.telemetry.engine" class="text-zinc-500"> · {{ store.telemetry.engine }}</span>
          </span>
        </div>

        <!-- Débit instantané GPU (toujours visible ; « — » si hors ligne ou sans génération) -->
        <div class="flex items-center gap-1.5">
          <span class="text-zinc-500">Instantané</span>
          <span
            v-if="store.telemetry.online && store.telemetry.gpuTps > 0"
            class="font-mono text-emerald-300"
            :title="`Débit instantané de génération sur le GPU (${store.telemetry.engine || 'serveur d\'inférence'}), relevé toutes les 2 s. Ne prend en compte que le décodage des tokens.`"
          >
            {{ store.telemetry.gpuTps.toFixed(1) }} tok/s
          </span>
          <span v-else class="font-mono text-zinc-500" :title="store.telemetry.online ? 'Serveur en ligne mais sans génération en cours : aucun débit instantané mesuré.' : 'Serveur MinisForum hors ligne : aucun débit instantané mesuré.'">
            —
          </span>
        </div>

        <!-- Débit moyen session (toujours visible) -->
        <div
          class="flex items-center gap-1.5"
          title="Débit moyen de la session agent : tokens de sortie divisés par la durée de la session (base SQLite). Inclut la réflexion, les appels d'outils et les pauses — toujours inférieur au débit instantané."
        >
          <span class="text-zinc-500">Session moy.</span>
          <span class="font-mono" :class="store.telemetry.sessionAvgTps > 0 ? 'text-zinc-300' : 'text-zinc-600'">
            {{ store.telemetry.sessionAvgTps > 0 ? store.telemetry.sessionAvgTps.toFixed(1) : '—' }} tok/s
          </span>
        </div>

        <!-- Occupation du contexte -->
        <div class="flex items-center gap-2">
          <span class="text-zinc-500">Contexte</span>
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

    <!-- BARRE DE PHASES DU PIPELINE -->
    <div class="h-8 border-b border-zinc-800/80 bg-zinc-900/30 px-4 flex items-center gap-2 shrink-0">
      <template v-for="(phase, idx) in pipelinePhases" :key="phase.label">
        <div
          class="flex items-center gap-1.5 text-[11px] font-medium px-2 py-0.5 rounded-full transition"
          :class="{
            'bg-emerald-500/15 text-emerald-300': phase.done && !phase.active,
            'bg-cyan-500/15 text-cyan-300 border border-cyan-500/40': phase.active,
            'text-zinc-600': !phase.done && !phase.active,
          }"
        >
          <CheckCircle2 v-if="phase.done && !phase.active" class="w-3 h-3" />
          <Loader2 v-else-if="phase.active" class="w-3 h-3 animate-spin" />
          <span v-else class="w-3 h-3 rounded-full border border-current inline-block scale-75" />
          {{ phase.label }}
        </div>
        <span v-if="idx < pipelinePhases.length - 1" class="text-zinc-700 text-[10px]">→</span>
      </template>
      <div class="flex-1" />
      <button
        v-if="store.isRunning"
        @click="store.stopRun()"
        class="flex items-center gap-1 text-[11px] bg-rose-500/20 hover:bg-rose-500/30 text-rose-400 border border-rose-500/30 px-2 py-0.5 rounded transition cursor-pointer"
      >
        <Square class="w-3 h-3" /> Stop
      </button>
    </div>

    <!-- WORKSPACE : RAIL + TIMELINE + PANNEAU À ONGLETS -->
    <main class="flex-1 flex overflow-hidden">

      <!-- RAIL GAUCHE : Specs & Actions -->
      <aside class="w-52 border-r border-zinc-800/80 flex flex-col bg-zinc-900/20 overflow-hidden shrink-0">
        <div class="p-3 border-b border-zinc-800/80 flex items-center justify-between shrink-0">
          <span class="text-xs font-semibold uppercase tracking-wider text-zinc-400">Spécifications</span>
          <span class="text-xs font-mono text-zinc-500">{{ store.specs.length }}</span>
        </div>

        <div class="flex-1 overflow-y-auto p-2 space-y-1">
          <div v-if="store.specs.length === 0" class="text-xs text-zinc-600 px-2 py-2">
            Aucune spec trouvée dans specs/*.md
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

        <!-- Actions empilées, Run dominant -->
        <div class="p-2.5 border-t border-zinc-800/80 space-y-1.5 shrink-0">
          <button
            @click="store.startRun('run')"
            :disabled="!store.projectPath || store.isRunning"
            class="w-full flex items-center justify-center gap-1.5 bg-cyan-600 hover:bg-cyan-500 disabled:opacity-40 text-white text-xs py-2 rounded font-semibold transition cursor-pointer"
          >
            <Play class="w-3.5 h-3.5" /> Run
          </button>
          <div class="grid grid-cols-2 gap-1.5">
            <button
              @click="store.startRun('plan')"
              :disabled="!store.projectPath || !store.selectedSpec || store.isRunning"
              class="flex items-center justify-center gap-1 bg-zinc-800 hover:bg-zinc-700 disabled:opacity-40 text-xs py-1.5 rounded font-medium transition cursor-pointer"
            >
              <Play class="w-3 h-3 text-cyan-400" /> Plan
            </button>
            <button
              @click="store.startRun('resume')"
              :disabled="!store.projectPath || store.isRunning"
              class="flex items-center justify-center gap-1 bg-zinc-800 hover:bg-zinc-700 disabled:opacity-40 text-xs py-1.5 rounded font-medium transition cursor-pointer"
            >
              <RotateCcw class="w-3 h-3 text-violet-400" /> Resume
            </button>
          </div>
        </div>
      </aside>

      <!-- CENTRE : Timeline des agents -->
      <section class="flex-1 flex flex-col overflow-hidden min-w-0">
        <div class="p-3 border-b border-zinc-800/80 flex items-center justify-between shrink-0">
          <div class="flex items-center gap-2">
            <Activity class="w-4 h-4 text-cyan-400" />
            <span class="text-xs font-semibold uppercase tracking-wider text-zinc-400">Orchestration & Agents</span>
          </div>
          <span v-if="store.isInspecting" class="flex items-center gap-1 text-[11px] text-zinc-500">
            <Loader2 class="w-3 h-3 animate-spin" /> Inspection…
          </span>
        </div>

        <div class="flex-1 p-3 overflow-y-auto space-y-1.5">
          <div v-if="store.dbDebugError" class="p-3 rounded bg-rose-950/60 border border-rose-500/40 text-xs font-mono text-rose-300 break-all">
            Diagnostic SQLite : {{ store.dbDebugError }}
          </div>

          <div v-if="store.events.length === 0 && !store.dbDebugError" class="text-xs text-zinc-500 text-center mt-8">
            Sélectionnez un dépôt et lancez une session pour observer les délégations d'agents en temps réel.
          </div>

          <button
            v-for="ev in sortedEvents"
            :key="ev.id"
            @click="store.inspectAgentSession(ev.sessionId)"
            class="w-full text-left p-2.5 rounded bg-zinc-900/70 hover:bg-zinc-800/80 border border-zinc-800/80 hover:border-cyan-500/40 flex items-center justify-between text-xs transition cursor-pointer group"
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
              <span class="text-zinc-300 break-words line-clamp-2">{{ ev.action }}</span>
            </div>
            <div class="flex items-center gap-2 shrink-0 ml-2">
              <span class="text-[10px] font-mono text-zinc-600">{{ formatTime(ev.timestamp) }}</span>
              <span class="text-[10px] text-zinc-500 group-hover:text-cyan-400">Inspecter →</span>
            </div>
          </button>
        </div>

        <!-- CHAMP DE PROMPT LIBRE & PRÉRÉGLAGES -->
        <div class="p-2.5 border-t border-zinc-800/80 bg-zinc-900/40 shrink-0 space-y-2">
          <div class="flex items-center justify-between gap-1.5">
            <span class="text-[10px] font-semibold uppercase tracking-wider text-zinc-500">Instruction libre (@feature-architect)</span>
            <div class="flex items-center gap-1">
              <button
                v-for="preset in quickPresets"
                :key="preset.label"
                @click="applyPreset(preset.prompt)"
                :disabled="!store.projectPath || store.isRunning"
                class="text-[10px] px-2 py-0.5 rounded bg-zinc-800 hover:bg-zinc-700 disabled:opacity-40 text-zinc-300 border border-zinc-700/80 transition cursor-pointer"
              >
                {{ preset.label }}
              </button>
            </div>
          </div>

          <div class="flex gap-2">
            <textarea
              v-model="store.customPrompt"
              @keydown="handlePromptKeydown"
              :disabled="!store.projectPath || store.isRunning"
              rows="2"
              placeholder="Ex: Corrige les avertissements Prettier dans matomo.js et demande un audit à @code-reviewer... (Ctrl+Entrée)"
              class="flex-1 bg-zinc-950 border border-zinc-800 rounded p-2 text-xs text-zinc-200 placeholder-zinc-600 resize-none focus:outline-none focus:border-cyan-500/50 disabled:opacity-50 select-text"
            />
            <button
              @click="store.sendCustomPrompt()"
              :disabled="!store.projectPath || store.isRunning || !store.customPrompt.trim()"
              class="px-3 rounded bg-cyan-600 hover:bg-cyan-500 disabled:opacity-40 text-white flex flex-col items-center justify-center gap-1 text-xs font-medium transition cursor-pointer shrink-0"
              title="Envoyer à @feature-architect (Ctrl+Entrée)"
            >
              <Send class="w-3.5 h-3.5" />
              <span>Envoyer</span>
            </button>
          </div>
        </div>
      </section>

      <!-- DROITE : Panneau à onglets Diff | PLAN.md | Logs -->
      <section class="w-[38%] max-w-xl border-l border-zinc-800/80 flex flex-col bg-zinc-900/10 overflow-hidden shrink-0">
        <div class="border-b border-zinc-800/80 flex items-center shrink-0">
          <button
            @click="rightTab = 'diff'"
            class="flex items-center gap-1.5 px-3 py-2.5 text-xs font-medium transition cursor-pointer border-b-2"
            :class="rightTab === 'diff' ? 'border-cyan-400 text-cyan-300' : 'border-transparent text-zinc-500 hover:text-zinc-300'"
          >
            <GitBranch class="w-3.5 h-3.5" /> Diff
            <span v-if="store.gitInfo.filesChanged > 0" class="text-[10px] font-mono bg-emerald-500/15 text-emerald-300 px-1.5 rounded-full">
              {{ store.gitInfo.filesChanged }}
            </span>
          </button>
          <button
            @click="rightTab = 'plan'"
            class="flex items-center gap-1.5 px-3 py-2.5 text-xs font-medium transition cursor-pointer border-b-2"
            :class="rightTab === 'plan' ? 'border-cyan-400 text-cyan-300' : 'border-transparent text-zinc-500 hover:text-zinc-300'"
          >
            <FileText class="w-3.5 h-3.5" /> PLAN.md
          </button>
          <button
            @click="rightTab = 'logs'"
            class="flex items-center gap-1.5 px-3 py-2.5 text-xs font-medium transition cursor-pointer border-b-2"
            :class="rightTab === 'logs' ? 'border-cyan-400 text-cyan-300' : 'border-transparent text-zinc-500 hover:text-zinc-300'"
          >
            <Terminal class="w-3.5 h-3.5" /> Logs
            <span v-if="store.logs.length > 0" class="text-[10px] font-mono bg-zinc-800 text-zinc-400 px-1.5 rounded-full">
              {{ store.logs.length }}
            </span>
          </button>
          <div class="flex-1" />
          <span class="text-[11px] font-mono text-zinc-500 px-2 truncate" :title="store.gitInfo.branch">
            {{ store.gitInfo.branch }} · {{ store.gitInfo.stashCount }} stash{{ store.gitInfo.stashCount > 1 ? 's' : '' }}
          </span>
          <button
            @click="store.refreshGit()"
            :disabled="!store.projectPath"
            class="p-1.5 mr-1 rounded hover:bg-zinc-800 text-zinc-400 hover:text-zinc-200 disabled:opacity-40 transition cursor-pointer"
            title="Rafraîchir le diff"
          >
            <RefreshCw class="w-3.5 h-3.5" />
          </button>
        </div>

        <!-- Onglet Diff -->
        <div v-if="rightTab === 'diff'" class="flex-1 p-3 overflow-y-auto font-mono text-[11px] leading-relaxed select-text">
          <div v-if="diffLines.length === 0" class="text-zinc-500 text-center mt-12">
            Aucun changement détecté par rapport à develop.
          </div>
          <div
            v-for="(line, i) in diffLines"
            :key="i"
            :class="lineClass(line)"
            class="whitespace-pre-wrap break-all px-1"
          >
            {{ line || ' ' }}
          </div>
        </div>

        <!-- Onglet PLAN.md -->
        <div v-else-if="rightTab === 'plan'" class="flex-1 flex flex-col p-3 overflow-hidden">
          <div class="flex items-center justify-between gap-2 mb-2 shrink-0">
            <span class="text-xs font-semibold uppercase tracking-wider text-zinc-400">Contrat PLAN.md</span>
            <div class="flex items-center gap-2">
              <MarkdownToggle v-model="planViewMode" />
              <button
                @click="handleSavePlan"
                :disabled="!store.projectPath"
                class="flex items-center gap-1 text-xs px-2 py-0.5 rounded bg-zinc-800 hover:bg-zinc-700 disabled:opacity-40 text-zinc-300 transition cursor-pointer"
              >
                <Save class="w-3 h-3 text-cyan-400" />
                <span>{{ planSavedFeedback ? 'Enregistré' : 'Sauver' }}</span>
              </button>
            </div>
          </div>
          <textarea
            v-if="planViewMode === 'raw'"
            v-model="store.planContent"
            placeholder="En attente de génération du contrat..."
            class="flex-1 w-full bg-zinc-950 border border-zinc-800 rounded p-2.5 text-xs font-mono text-zinc-300 resize-none focus:outline-none focus:border-cyan-500/50 select-text"
          />
          <MarkdownView
            v-else
            :content="store.planContent"
            placeholder="En attente de génération du contrat..."
            class="flex-1 w-full bg-zinc-950 border border-zinc-800 rounded p-3 overflow-y-auto select-text"
          />
        </div>

        <!-- Onglet Logs -->
        <div v-else ref="logsContainer" class="flex-1 p-2 overflow-y-auto font-mono text-[11px] space-y-0.5 select-text bg-zinc-950">
          <div v-if="store.logs.length === 0" class="text-zinc-600 text-center mt-8">
            Aucun log pour le moment.
          </div>
          <div
            v-for="(log, idx) in store.logs"
            :key="idx"
            :class="{
              'text-zinc-300': log.stream === 'stdout',
              'text-rose-400': log.stream === 'stderr',
              'text-cyan-400': log.stream === 'system'
            }"
            class="break-all"
          >
            {{ log.line }}
          </div>
        </div>
      </section>
    </main>

    <!-- DRAWER : Inspection d'une sous-session -->
    <Transition
      enter-active-class="transition-transform duration-200 ease-out"
      enter-from-class="translate-x-full"
      enter-to-class="translate-x-0"
      leave-active-class="transition-transform duration-150 ease-in"
      leave-from-class="translate-x-0"
      leave-to-class="translate-x-full"
    >
      <div
        v-if="store.inspectedSession"
        class="fixed inset-y-0 right-0 w-[480px] max-w-full bg-zinc-900 border-l border-zinc-700 shadow-2xl flex flex-col z-50"
      >
        <div class="p-3 border-b border-zinc-800 flex items-start justify-between gap-3 shrink-0">
          <div>
            <div class="flex items-center gap-2">
              <span class="font-mono text-sm font-semibold text-cyan-300">@{{ store.inspectedSession.agentName }}</span>
              <span class="text-[11px] font-mono text-zinc-500">{{ store.inspectedSession.sessionId }}</span>
            </div>
            <p class="text-xs text-zinc-400 mt-1">{{ store.inspectedSession.title }}</p>
          </div>
          <div class="flex items-center gap-2 shrink-0">
            <span
              v-if="store.inspectedSession.verdict"
              class="flex items-center gap-1 text-xs font-semibold px-2.5 py-1 rounded-full"
              :class="store.inspectedSession.verdict === 'VALIDÉ'
                ? 'bg-emerald-500/15 text-emerald-300 border border-emerald-500/30'
                : 'bg-amber-500/15 text-amber-300 border border-amber-500/30'"
            >
              <CheckCircle2 v-if="store.inspectedSession.verdict === 'VALIDÉ'" class="w-3.5 h-3.5" />
              <AlertTriangle v-else class="w-3.5 h-3.5" />
              {{ store.inspectedSession.verdict }}
            </span>
            <button
              @click="store.closeInspection()"
              class="p-1 rounded hover:bg-zinc-800 text-zinc-400 hover:text-zinc-200 transition cursor-pointer"
              title="Fermer"
            >
              <X class="w-4 h-4" />
            </button>
          </div>
        </div>

        <div class="flex-1 p-4 overflow-y-auto space-y-4 select-text">
          <div v-if="store.inspectedSession.modifiedFiles.length > 0" class="space-y-1.5">
            <h3 class="text-[11px] font-semibold uppercase tracking-wider text-zinc-400 flex items-center gap-1.5">
              <FileCode2 class="w-3.5 h-3.5 text-emerald-400" />
              Fichiers modifiés ({{ store.inspectedSession.modifiedFiles.length }})
            </h3>
            <div class="bg-zinc-900/60 border border-zinc-800/80 rounded p-2 space-y-1">
              <div
                v-for="file in store.inspectedSession.modifiedFiles"
                :key="file"
                class="text-xs font-mono text-emerald-300 truncate"
              >
                {{ file }}
              </div>
            </div>
          </div>

          <div class="space-y-1.5">
            <h3 class="text-[11px] font-semibold uppercase tracking-wider text-zinc-400 flex items-center gap-1.5">
              <Wrench class="w-3.5 h-3.5 text-violet-400" />
              Appels d'outils ({{ store.inspectedSession.toolCalls.length }})
            </h3>
            <div class="space-y-1.5">
              <div
                v-for="tc in store.inspectedSession.toolCalls"
                :key="tc.id"
                class="p-2 rounded bg-zinc-900/60 border border-zinc-800/80 text-xs"
              >
                <div class="flex items-center justify-between gap-2">
                  <span class="font-mono text-violet-300 font-semibold">{{ tc.tool }}</span>
                  <span
                    class="text-[10px] px-1.5 py-0.5 rounded font-mono"
                    :class="tc.status === 'error' ? 'bg-rose-500/20 text-rose-300' : 'bg-zinc-800 text-zinc-400'"
                  >
                    {{ tc.status }}
                  </span>
                </div>
                <div class="font-mono text-[11px] text-zinc-300 mt-1 break-all">{{ tc.summary }}</div>
                <pre
                  v-if="tc.outputPreview"
                  class="mt-1.5 p-1.5 rounded bg-zinc-950 text-[10px] font-mono text-zinc-500 overflow-x-auto whitespace-pre-wrap"
                >{{ tc.outputPreview }}</pre>
              </div>
            </div>
          </div>

          <div v-if="store.inspectedSession.finalMessage" class="space-y-1.5">
            <div class="flex items-center justify-between gap-2">
              <h3 class="text-[11px] font-semibold uppercase tracking-wider text-zinc-400">Rapport de synthèse</h3>
              <MarkdownToggle v-model="reportViewMode" />
            </div>
            <div
              v-if="reportViewMode === 'raw'"
              class="max-h-80 overflow-y-auto p-3 rounded bg-zinc-900/80 border border-zinc-800 text-xs text-zinc-200 whitespace-pre-wrap leading-relaxed select-text"
            >
              {{ store.inspectedSession.finalMessage }}
            </div>
            <MarkdownView
              v-else
              :content="store.inspectedSession.finalMessage"
              class="max-h-80 overflow-y-auto p-3 rounded bg-zinc-900/80 border border-zinc-800 select-text"
            />
          </div>
        </div>
      </div>
    </Transition>

    <!-- FOOTER : Version & mise à jour -->
    <footer class="h-7 border-t border-zinc-800/80 bg-zinc-900/60 px-4 flex items-center justify-between shrink-0 text-[11px] text-zinc-500">
      <span class="font-mono">v{{ appVersion }}</span>
      <div class="flex items-center gap-2">
        <button
          v-if="updateState === 'available' && pendingUpdate"
          @click="installUpdate"
          class="flex items-center gap-1 px-2 py-0.5 rounded bg-emerald-500/15 text-emerald-300 border border-emerald-500/40 hover:bg-emerald-500/25 transition"
        >
          <Sparkles class="w-3 h-3" />
          Mettre à jour vers v{{ pendingUpdate.version }}
        </button>
        <span
          v-else-if="updateState !== 'idle'"
          class="flex items-center gap-1"
          :title="updateState === 'error' && updateError ? updateError : undefined"
        >
          <Loader2 v-if="updateState === 'checking' || updateState === 'downloading'" class="w-3 h-3 animate-spin" />
          <CheckCircle2 v-else-if="updateState === 'up-to-date'" class="w-3 h-3 text-emerald-500" />
          <AlertTriangle v-else class="w-3 h-3 text-amber-500" />
          {{ updateLabel }}
        </span>
      </div>
    </footer>
  </div>
</template>