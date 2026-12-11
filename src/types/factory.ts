export interface TelemetryData {
  online: boolean;
  tokensPerSecond: number;
  contextUsed: number;
  contextMax: number;
  activeModel: 'qwen4' | 'qwen4-fast' | 'idle';
}

export interface AgentEvent {
  id: string;
  agent: string;
  action: string;
  status: 'running' | 'completed' | 'error';
  timestamp: string;
}
