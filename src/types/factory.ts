export interface TelemetryData {
  online: boolean;
  /** Débit instantané de décodage GPU (llama.cpp /metrics ou /slots) */
  gpuTps: number;
  /** Débit moyen sur la session (tokens de sortie / durée, base SQLite) */
  sessionAvgTps: number;
  contextUsed: number;
  contextMax: number;
  activeModel: string;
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
