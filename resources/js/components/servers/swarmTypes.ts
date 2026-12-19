export interface SwarmStatus {
    state: string;
    active: boolean;
    manager: boolean;
    node_id: string | null;
    node_addr: string | null;
    nodes: number;
    managers: number;
    cluster_id: string | null;
    error: string | null;
}

export interface SwarmNode {
    id: string;
    hostname: string;
    role: 'manager' | 'worker';
    availability: 'active' | 'pause' | 'drain';
    status: string;
    addr: string;
    leader: boolean;
    reachability: string | null;
    engine_version: string;
    labels: Record<string, string>;
    current: boolean;
    /** The manager server that answers for this node's cluster; set when several clusters are listed together. */
    server_id?: number;
}

export interface SwarmOverview {
    status: SwarmStatus;
    nodes: SwarmNode[];
    /** Why the node list is empty although the Swarm is active. */
    nodes_error?: string | null;
    control_server_id?: number | null;
    /** How many clusters were merged into this overview ("All" mode). */
    clusters?: number;
}

/** What `PATCH /servers/{id}/swarm/nodes/{node}` accepts; labels apply together with role and availability. */
export interface NodeChange {
    role?: 'manager' | 'worker';
    availability?: 'active' | 'pause' | 'drain';
    add_labels?: Record<string, string>;
    remove_labels?: string[];
}

/** A registered server that is not part of any Swarm cluster. */
export interface StandaloneServer {
    id: number;
    name: string;
    host: string;
    public_ip?: string | null;
    os_info?: string | null;
}

export interface JoinRequest {
    server: StandaloneServer;
    managerId?: number;
    role?: 'worker' | 'manager';
}

export interface MoveRequest extends JoinRequest {
    managerId: number;
    role: 'worker' | 'manager';
    clusterName: string;
    sourceRole?: 'leader' | 'manager' | 'worker';
    sourceClusterName?: string;
    dissolvesCluster?: boolean;
}

export interface SwarmManagerServer {
    id: number;
    name: string;
    host: string;
    os_info?: string | null;
}

/** Node labels are matched by placement constraints; the daemon reserves its own prefixes. */
const RESERVED_LABEL_PREFIXES = ['com.docker.', 'io.docker.', 'org.dockerproject.'];

export function labelError(key: string, value: string): string | null {
    if (!/^[A-Za-z0-9][A-Za-z0-9_./-]{0,127}$/.test(key)) {
        return 'Keys start with a letter or digit and use letters, digits, _ . / -';
    }
    if (RESERVED_LABEL_PREFIXES.some((prefix) => key.startsWith(prefix))) return 'That prefix is reserved by Docker.';
    if (!/^[A-Za-z0-9_.:/@+-]{0,128}$/.test(value)) return 'Values use letters, digits and _ . : / @ + -';
    return null;
}

/** The change that turns `before` into `after`, or null when nothing differs. */
export function labelChange(
    before: Record<string, string>,
    after: Record<string, string>,
): Pick<NodeChange, 'add_labels' | 'remove_labels'> | null {
    const add_labels = Object.fromEntries(Object.entries(after).filter(([key, value]) => before[key] !== value));
    const remove_labels = Object.keys(before).filter((key) => !(key in after));
    if (Object.keys(add_labels).length === 0 && remove_labels.length === 0) return null;
    return { add_labels, remove_labels };
}

/** The last Swarm state read for the server that answers for one cluster. */
export interface ClusterSnapshot {
    server_id: number;
    overview: SwarmOverview | null;
    /** Why the latest read failed; the overview is then the last good one. */
    error: string | null;
    synced_at: string | null;
}

/** The Swarm columns of a panel server, pushed so open pages restyle without reloading. */
export interface SwarmServerState {
    id: number;
    swarm_role: 'manager' | 'worker' | null;
    swarm_state: string | null;
    swarm_node_id?: string | null;
    swarm_cluster_id: string | null;
}

/** A cluster and the server that answers for it. */
export interface SwarmClusterRef {
    cluster_id: string | null;
    server_id: number;
}

/** A `swarm.snapshot` broadcast. */
export interface SwarmSnapshotEvent {
    workspace_id?: number | null;
    snapshots: ClusterSnapshot[];
    clusters: SwarmClusterRef[];
    servers: SwarmServerState[];
}
