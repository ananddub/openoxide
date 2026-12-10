export type AgentStatus = 'connected' | 'disconnected' | 'updating' | 'unreachable';

export interface AgentMetrics {
    cpu_percent: number;
    mem_used: number;
    mem_total: number;
    disk_used: number;
    disk_total: number;
    load1: number;
    containers_running: number;
}

export interface AgentOverview {
    status: AgentStatus;
    live: boolean;
    version: string | null;
    error: string | null;
    latest_version: string | null;
    arch: string | null;
    connected_at: string | null;
    last_heartbeat_at: string | null;
    metrics: AgentMetrics | null;
    history: Array<AgentMetrics & { recorded_at: string }>;
}

export interface AgentCommandRun {
    id: number;
}

export type CommandKind = 'ping' | 'docker_ps' | 'docker_logs' | 'docker_restart' | 'docker_stop' | 'git_pull';
