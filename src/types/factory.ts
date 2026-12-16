export interface TelemetryData {
  online: boolean;
  /** Débit instantané de décodage GPU (moteur d'inférence actif : Strata ou Llama.cpp) */
  gpuTps: number;
  /** Débit moyen sur la session (tokens de sortie / durée, base SQLite) */
  sessionAvgTps: number;
  contextUsed: number;
  contextMax: number;
  activeModel: string;
  /** Moteur d'inférence détecté pour le modèle chargé (ex. Strata, Llama.cpp) */
  engine: string | null;
}

export interface AgentEvent {
  id: string;
  sessionId: string;
  parentSessionId: string | null;
  agent: string;
  action: string;
  toolName: string | null;
  status: 'running' | 'completed' | 'error';
  timestamp: number;
}
