<script setup lang="ts">
import { computed, onMounted } from 'vue';
import { open } from '@tauri-apps/plugin-dialog';
import { 
  Cpu, Play, Square, RotateCcw, FolderOpen, 
  FileText, GitBranch, Activity, Sparkles 
} from '@lucide/vue';
import { useFactoryStore } from './stores/factory';

const store = useFactoryStore();

// Démarre l'écoute des événements SQLite (opencode.db) dès l'ouverture de la fenêtre
onMounted(() => {
  store.initListeners();
});

const contextPercent = computed(() => 
  Math.min(100, Math.round((store.telemetry.contextUsed / store.telemetry.contextMax) * 100))
);

async function pickRepository() {
  const selected = await open({ directory: true, multiple: false });
  if (typeof selected === 'string') {
    await store.selectProject(selected);
  }
}
</script>

<template>
  <div class="h-screen w-screen bg-zinc-950 text-zinc-100 flex flex-col overflow-hidden font-sans select-none">
    
    <!-- TOPBAR : Télémétrie MinisForum & Contexte -->
    <header class="h-12 border-b border-zinc-800/80 bg-zinc-900/60 backdrop-blur px-4 flex items-center justify-between">
      <div class="flex items-center gap-3">
        <div class="flex items-center gap-2 text-cyan-400 font-semibold tracking-tight">
          <Sparkles class="w-4 h-4" />
          <span>DARK FACTORY STUDIO</span>
        </div>
        <button 
          @click="pickRepository"
          class="flex items-center gap-1.5 text-xs bg-zinc-800 hover:bg-zinc-700 text-zinc-300 px-2.5 py-1 rounded border border-zinc-700 transition"
        >
          <FolderOpen class="w-3.5 h-3.5 text-cyan-400" />
          <span class="truncate max-w-56">{{ store.projectPath || 'Ouvrir un dépôt...' }}</span>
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
      
      <!-- PANNEAU GAUCHE : Specs & Contrat PLAN.md (3 cols) -->
      <section class="col-span-3 border-r border-zinc-800/80 flex flex-col bg-zinc-900/20">
        <div class="p-3 border-b border-zinc-800/80 flex items-center justify-between">
          <span class="text-xs font-semibold uppercase tracking-wider text-zinc-400">Spécifications</span>
          <span class="text-xs font-mono text-zinc-500">{{ store.specs.length }}</span>
        </div>

        <div class="max-h-44 overflow-y-auto p-2 space-y-1 border-b border-zinc-800/80">
          <button
            v-for="spec in store.specs"
            :key="spec"
            @click="store.selectedSpec = spec"
            class="w-full flex items-center gap-2 px-2.5 py-1.5 rounded text-xs text-left transition"
            :class="store.selectedSpec === spec ? 'bg-cyan-500/15 text-cyan-300 border border-cyan-500/30' : 'text-zinc-400 hover:bg-zinc-800/60'"
          >
            <FileText class="w-3.5 h-3.5 shrink-0" />
            <span class="truncate">{{ spec }}</span>
          </button>
        </div>

        <!-- Contrôles d'orchestration -->
        <div class="p-2.5 border-b border-zinc-800/80 grid grid-cols-3 gap-1.5">
          <button class="flex items-center justify-center gap-1 bg-zinc-800 hover:bg-zinc-700 text-xs py-1.5 rounded font-medium">
            <Play class="w-3 h-3 text-cyan-400" /> Plan
          </button>
          <button class="flex items-center justify-center gap-1 bg-cyan-600 hover:bg-cyan-500 text-white text-xs py-1.5 rounded font-medium">
            <Play class="w-3 h-3" /> Run
          </button>
          <button class="flex items-center justify-center gap-1 bg-zinc-800 hover:bg-zinc-700 text-xs py-1.5 rounded font-medium">
            <RotateCcw class="w-3 h-3 text-violet-400" /> Resume
          </button>
        </div>

        <!-- Éditeur PLAN.md -->
        <div class="flex-1 flex flex-col p-3 overflow-hidden">
          <span class="text-xs font-semibold uppercase tracking-wider text-zinc-400 mb-2">Contrat PLAN.md</span>
          <textarea
            v-model="store.planContent"
            placeholder="En attente de génération du contrat..."
            class="flex-1 w-full bg-zinc-950 border border-zinc-800 rounded p-2.5 text-xs font-mono text-zinc-300 resize-none focus:outline-none focus:border-cyan-500/50"
          />
        </div>
      </section>

      <!-- PANNEAU CENTRAL : Flux Multi-Agents (5 cols) -->
      <section class="col-span-5 border-r border-zinc-800/80 flex flex-col">
        <div class="p-3 border-b border-zinc-800/80 flex items-center justify-between">
          <div class="flex items-center gap-2">
            <Activity class="w-4 h-4 text-cyan-400" />
            <span class="text-xs font-semibold uppercase tracking-wider text-zinc-400">Orchestration & Agents</span>
          </div>
          <button v-if="store.isRunning" class="flex items-center gap-1 text-xs bg-rose-500/20 text-rose-400 border border-rose-500/30 px-2 py-0.5 rounded">
            <Square class="w-3 h-3" /> Stop
          </button>
        </div>
        <div class="flex-1 p-4 overflow-y-auto space-y-3">
          <div class="text-xs text-zinc-500 text-center mt-12">
            Sélectionnez un dépôt et lancez une session pour observer les délégations d'agents en temps réel.
          </div>
        </div>
      </section>

      <!-- PANNEAU DROIT : Diff Git develop...HEAD (4 cols) -->
      <section class="col-span-4 flex flex-col bg-zinc-900/10">
        <div class="p-3 border-b border-zinc-800/80 flex items-center justify-between">
          <div class="flex items-center gap-2">
            <GitBranch class="w-4 h-4 text-emerald-400" />
            <span class="text-xs font-semibold uppercase tracking-wider text-zinc-400">Diff vs develop</span>
          </div>
        </div>
        <div class="flex-1 p-4 overflow-y-auto font-mono text-xs text-zinc-400">
          Aucun changement détecté par rapport à develop.
        </div>
      </section>

    </main>
  </div>
</template>
