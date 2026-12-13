# Dark Factory Studio

**Cockpit de supervision pour votre usine logicielle autonome.**

Dark Factory Studio est une application de bureau (Windows, Linux, macOS) qui supervise des agents de codage IA travaillant en autonomie sur vos dépôts Git. Elle offre une vision temps réel de l'activité des agents, des performances du serveur d'inférence, et permet de piloter le pipeline de développement piloté par IA.

## ✨ Fonctionnalités

### 📊 Tableau de bord temps réel

- **Statut du serveur d'inférence** : connexion au serveur llama.cpp (MinisForum), modèle actif, TPS instantané et TPS moyen de la session
- **Jauge de contexte** : visualisation de l'utilisation de la fenêtre de contexte du modèle (tokens utilisés / max)
- **Pipeline d'agents** : suivi des phases Spec → Plan → Build → Review avec les agents en cours

### 🤖 Supervision des agents

- **Inspection des sessions** : exploration des sessions d'agents (opencode), consultation des messages et des outils utilisés
- **Diff Git en temps réel** : visualisation des modifications apportées par les agents au code source
- **Logs du runner** : suivi de l'exécution des agents en direct

### 🛠️ Pilotage

- **Mode Plan** : édition du plan de développement avant exécution
- **Lancement/arrêt du factory** : démarrage et arrêt des agents depuis l'interface
- **Auto-update** : mises à jour de l'application intégrées (Tauri updater)

## 🏗️ Architecture

```mermaid
graph TB
    subgraph "Application de bureau (Tauri)"
        UI[Interface Vue 3 + Pinia]
        Rust[Backend Rust]
        UI <-->|IPC / événements| Rust
    end

    subgraph "Serveur d'inférence"
        Llama[llama.cpp /metrics]
    end

    subgraph "Dépôt local ou WSL"
        DB[(opencode.db SQLite)]
        Git[Dépôt Git]
    end

    Rust -->|polling HTTP| Llama
    Rust -->|lecture seule| DB
    Rust -->|git diff| Git
```

- **Frontend** : application Vue 3 mono-page qui affiche le tableau de bord et communique avec le backend via les commandes Tauri et les événements push
- **Backend Rust** : watchers asynchrones (tokio) qui pollent la base SQLite d'opencode et les métriques llama.cpp, puis émettent les événements vers le frontend
- **WSL** : support natif de l'exécution des agents et de la lecture de la base SQLite via WSL (Ubuntu-24.04 par défaut)

## 🧰 Pile technologique

| Couche | Technologies |
|---|---|
| **Frontend** | Vue 3.5 (Composition API, `<script setup>`), TypeScript 6, Pinia 4, Tailwind CSS 4, Vite 8, Lucide (icônes) |
| **Backend** | Rust, Tauri 2, tokio (async), rusqlite (SQLite lecture seule), node:sqlite (via WSL) |
| **Métriques** | Polling HTTP du endpoint `/metrics` de llama.cpp (format Prometheus) |
| **Packaging** | Tauri bundler — MSI/NSIS (Windows), AppImage/deb/rpm (Linux), dmg/app (macOS) |
| **CI/CD** | GitHub Actions — releases multi-plateformes avec auto-update |

## 📁 Structure du projet

```
dark-factory-studio/
├── src/                    # Frontend Vue 3
│   ├── App.vue             # Composant principal (tableau de bord)
│   ├── stores/             # Stores Pinia (état factory)
│   ├── types/              # Types TypeScript (TelemetryData, AgentEvent…)
│   └── components/         # Composants UI
├── src-tauri/              # Backend Rust (Tauri 2)
│   └── src/
│       ├── lib.rs          # Initialisation, plugins, état partagé
│       ├── commands.rs     # Commandes Tauri (git diff, inspection, factory)
│       └── watchers.rs     # Watchers SQLite + métriques llama.cpp
├── docs/
│   └── RELEASE.md          # Guide du workflow de release
└── .github/workflows/      # CI/CD (release-prepare, release)
```

## 🚀 Démarrage

### Prérequis

- [Node.js](https://nodejs.org/) 24+
- [pnpm](https://pnpm.io/) 12+ (`corepack enable` puis `corepack use pnpm@latest`)
- [Rust](https://rustup.rs/) (stable)
- [Microsoft C++ Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) (Windows)
- [WebView2](https://developer.microsoft.com/microsoft-edge/webview2/) (Windows, préinstallé sur les systèmes récents)

### Installation

```bash
git clone https://github.com/ch-benard/dark-factory-studio.git
cd dark-factory-studio
pnpm install
```

### Développement

```bash
pnpm tauri dev
```

### Build de production

```bash
pnpm tauri build
```

Les installeurs sont générés dans `src-tauri/target/release/bundle/`.

## 🔄 Workflow de développement et de release

Le projet suit un workflow Git structuré :

- **Développement** sur des branches dédiées (`feature/*`, `fix/*`) avec des PR vers `develop`
- **Releases** via la branche `main` : l'action *Prepare Release* bumper la version sur `develop`, crée la PR de release, et le merge dans `main` déclenche le build multi-plateformes et la publication de la release GitHub

📖 Guide complet : [docs/RELEASE.md](docs/RELEASE.md)

## 📄 Licence

Ce projet est distribué sous licence [GPL-3.0](LICENSE) — vous êtes libre de l'utiliser et de le modifier, à condition de partager vos travaux dérivés sous la même licence, en citant ce projet.