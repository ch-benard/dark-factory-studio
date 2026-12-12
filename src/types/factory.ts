export interface TelemetryData {
  online: boolean;
  tokensPerSecond: number;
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
