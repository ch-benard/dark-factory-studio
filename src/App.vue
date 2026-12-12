<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';
import { open } from '@tauri-apps/plugin-dialog';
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
  ArrowLeft,
  CheckCircle2,
  AlertTriangle,
  FileCode2,
  Wrench,
  Send,
} from '@lucide/vue';
import { useFactoryStore } from './stores/factory';

const store = useFactoryStore();
const planSavedFeedback = ref(false);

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

const contextPercent = computed(() =>
  Math.min(100, Math.round((store.telemetry.contextUsed / store.telemetry.contextMax) * 100))
);

const diffLines = computed(() => {
  if (!store.gitInfo.diff) return [];
  return store.gitInfo.diff.split('\n');
});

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

      <!-- Métriques Inférence (192.168.1.133) -->
      <div class="flex items-center gap-5 text-xs">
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

    <!-- WORKSPACE 3 COLONNES -->
    <main class="flex-1 grid grid-cols-12 overflow-hidden">
      
      <!-- PANNEAU GAUCHE : Specs, Orchestration & Contrat PLAN.md (3 cols) -->
      <section class="col-span-3 border-r border-zinc-800/80 flex flex-col bg-zinc-900/20 overflow-hidden">
        <div class="p-3 border-b border-zinc-800/80 flex items-center justify-between shrink-0">
          <span class="text-xs font-semibold uppercase tracking-wider text-zinc-400">Spécifications</span>
          <span class="text-xs font-mono text-zinc-500">{{ store.specs.length }}</span>
        </div>

        <div class="max-h-36 overflow-y-auto p-2 space-y-1 border-b border-zinc-800/80 shrink-0">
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

        <!-- Contrôles d'orchestration standards -->
        <div class="p-2.5 border-b border-zinc-800/80 grid grid-cols-3 gap-1.5 shrink-0">
          <button
            @click="store.startRun('plan')"
            :disabled="!store.projectPath || !store.selectedSpec || store.isRunning"
            class="flex items-center justify-center gap-1 bg-zinc-800 hover:bg-zinc-700 disabled:opacity-40 text-xs py-1.5 rounded font-medium transition cursor-pointer"
          >
            <Play class="w-3 h-3 text-cyan-400" /> Plan
          </button>
          <button
            @click="store.startRun('run')"
            :disabled="!store.projectPath || store.isRunning"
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
          <div class="flex items-center justify-between mb-2 shrink-0">
            <span class="text-xs font-semibold uppercase tracking-wider text-zinc-400">Contrat PLAN.md</span>
            <button
              @click="handleSavePlan"
              :disabled="!store.projectPath"
              class="flex items-center gap-1 text-xs px-2 py-0.5 rounded bg-zinc-800 hover:bg-zinc-700 disabled:opacity-40 text-zinc-300 transition cursor-pointer"
            >
              <Save class="w-3 h-3 text-cyan-400" />
              <span>{{ planSavedFeedback ? 'Enregistré' : 'Sauver' }}</span>
            </button>
          </div>
          <textarea
            v-model="store.planContent"
            placeholder="En attente de génération du contrat..."
            class="flex-1 w-full bg-zinc-950 border border-zinc-800 rounded p-2.5 text-xs font-mono text-zinc-300 resize-none focus:outline-none focus:border-cyan-500/50 select-text"
          />
        </div>
      </section>

      <!-- PANNEAU CENTRAL : Flux Multi-Agents, Prompt Libre & Logs CLI (5 cols) -->
      <section class="col-span-5 border-r border-zinc-800/80 flex flex-col overflow-hidden">
        <div class="p-3 border-b border-zinc-800/80 flex items-center justify-between shrink-0">
          <div class="flex items-center gap-2">
            <Activity class="w-4 h-4 text-cyan-400" />
            <span class="text-xs font-semibold uppercase tracking-wider text-zinc-400">
              {{ store.inspectedSession ? 'Inspection Sous-Session' : 'Orchestration & Agents' }}
            </span>
          </div>
          <div class="flex items-center gap-2">
            <button
              v-if="store.inspectedSession"
              @click="store.closeInspection()"
              class="flex items-center gap-1 text-xs bg-zinc-800 hover:bg-zinc-700 text-zinc-200 px-2 py-0.5 rounded border border-zinc-700 transition cursor-pointer"
            >
              <ArrowLeft class="w-3 h-3" /> Retour
            </button>
            <button
              v-if="store.isRunning"
              @click="store.stopRun()"
              class="flex items-center gap-1 text-xs bg-rose-500/20 hover:bg-rose-500/30 text-rose-400 border border-rose-500/30 px-2 py-0.5 rounded transition cursor-pointer"
            >
              <Square class="w-3 h-3" /> Stop
            </button>
          </div>
        </div>

        <!-- VUE DÉTAILLÉE D'UN SOUS-AGENT AU CLIC -->
        <div v-if="store.inspectedSession" class="flex-1 p-4 overflow-y-auto space-y-4 select-text">
          <div class="p-3 rounded-lg bg-zinc-900/90 border border-zinc-800 flex items-start justify-between gap-3">
            <div>
              <div class="flex items-center gap-2">
                <span class="font-mono text-sm font-semibold text-cyan-300">@{{ store.inspectedSession.agentName }}</span>
                <span class="text-[11px] font-mono text-zinc-500">{{ store.inspectedSession.sessionId }}</span>
              </div>
              <p class="text-xs text-zinc-400 mt-1">{{ store.inspectedSession.title }}</p>
            </div>
            <span
              v-if="store.inspectedSession.verdict"
              class="flex items-center gap-1 text-xs font-semibold px-2.5 py-1 rounded-full shrink-0"
              :class="store.inspectedSession.verdict === 'VALIDÉ'
                ? 'bg-emerald-500/15 text-emerald-300 border border-emerald-500/30'
                : 'bg-amber-500/15 text-amber-300 border border-amber-500/30'"
            >
              <CheckCircle2 v-if="store.inspectedSession.verdict === 'VALIDÉ'" class="w-3.5 h-3.5" />
              <AlertTriangle v-else class="w-3.5 h-3.5" />
              {{ store.inspectedSession.verdict }}
            </span>
          </div>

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
            <h3 class="text-[11px] font-semibold uppercase tracking-wider text-zinc-400">Rapport de synthèse</h3>
            <div class="p-3 rounded bg-zinc-900/80 border border-zinc-800 text-xs text-zinc-200 whitespace-pre-wrap leading-relaxed">
              {{ store.inspectedSession.finalMessage }}
            </div>
          </div>
        </div>

        <!-- VUE TIMELINE DES AGENTS (PAR DÉFAUT) -->
        <div v-else class="flex-1 p-3 overflow-y-auto space-y-1.5">
          <div v-if="store.dbDebugError" class="p-3 rounded bg-rose-950/60 border border-rose-500/40 text-xs font-mono text-rose-300 break-all">
            Diagnostic SQLite : {{ store.dbDebugError }}
          </div>

          <div v-if="store.events.length === 0 && !store.dbDebugError" class="text-xs text-zinc-500 text-center mt-8">
            Sélectionnez un dépôt et lancez une session pour observer les délégations d'agents en temps réel.
          </div>

          <button
            v-for="ev in store.events"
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
            <span class="text-[10px] text-zinc-500 group-hover:text-cyan-400 shrink-0 ml-2">Inspecter →</span>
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

        <!-- Console de sortie CLI en direct -->
        <div class="h-32 border-t border-zinc-800/80 bg-zinc-950 flex flex-col shrink-0">
          <div class="px-3 py-1 border-b border-zinc-800/60 flex items-center gap-1.5 text-[11px] text-zinc-500">
            <Terminal class="w-3 h-3 text-cyan-400" />
            <span>Logs OpenCode</span>
          </div>
          <div class="flex-1 p-2 overflow-y-auto font-mono text-[11px] space-y-0.5 select-text">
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
        </div>
      </section>

      <!-- PANNEAU DROIT : Diff Git develop...HEAD (4 cols) -->
      <section class="col-span-4 flex flex-col bg-zinc-900/10 overflow-hidden">
        <div class="p-3 border-b border-zinc-800/80 flex items-center justify-between shrink-0">
          <div class="flex items-center gap-2">
            <GitBranch class="w-4 h-4 text-emerald-400" />
            <span class="text-xs font-semibold uppercase tracking-wider text-zinc-400">
              {{ store.gitInfo.branch }}
            </span>
            <span class="text-xs font-mono text-zinc-500">
              ({{ store.gitInfo.filesChanged }} fichier{{ store.gitInfo.filesChanged > 1 ? 's' : '' }})
            </span>
          </div>
          <div class="flex items-center gap-2">
            <span class="text-[11px] font-mono text-zinc-500" title="Stashs enregistrés">
              Stashs: {{ store.gitInfo.stashCount }}
            </span>
            <button
              @click="store.refreshGit()"
              :disabled="!store.projectPath"
              class="p-1 rounded hover:bg-zinc-800 text-zinc-400 hover:text-zinc-200 disabled:opacity-40 transition cursor-pointer"
              title="Rafraîchir le diff"
            >
              <RefreshCw class="w-3.5 h-3.5" />
            </button>
          </div>
        </div>

        <div class="flex-1 p-3 overflow-y-auto font-mono text-[11px] leading-relaxed select-text">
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
      </section>

    </main>
  </div>
</template>
