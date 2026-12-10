/** The picker value to start with: an online server if there is one, '' when there are none. */
export function defaultServerId(servers: { id: number; status: string }[]): string {
    const server = servers.find((s) => s.status === 'online') ?? servers[0];
    return server ? String(server.id) : '';
}
