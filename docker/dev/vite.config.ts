import { writeFileSync } from 'node:fs';
import { defineConfig, mergeConfig, type Plugin } from 'vite';
import config from '../../vite.config';

const hotFile = 'public/hot';

// The panel relays Vite on its own origin (OPENOXIDE_DEV_VITE_PROXY), so one tunnel or proxy to the web
// port serves everything. An empty hot file makes the page's asset tags origin-relative (`/@vite/client`).
const sameOriginHotFile: Plugin = {
    name: 'openoxide:same-origin-hot-file',
    configureServer(server) {
        // After laravel-vite-plugin has written the dev server URL there.
        server.httpServer?.once('listening', () => setImmediate(() => writeFileSync(hotFile, '')));
    },
};

export default defineConfig(
    mergeConfig(config, {
        // Compose supplies the browser settings independently of the host's Vite session.
        envDir: '/home/openoxide',
        plugins: [sameOriginHotFile],
        server: {
            host: '0.0.0.0',
            port: 5173,
            strictPort: true,
            // Empty keeps module URLs relative to whichever origin the page was opened on.
            origin: '',
            // Hot reload connects back to the page's own origin, which the panel relays to Vite.
            // Direct access on the Vite port (localhost, 127.0.0.1 or a LAN address) stays possible.
            cors: true,
        },
    }),
);
