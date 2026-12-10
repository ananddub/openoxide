import { defineConfig, mergeConfig } from 'vite';
import config from '../../vite.config';

const browserPort = Number(process.env.OPENOXIDE_DEV_VITE_PORT ?? 15173);

export default defineConfig(
    mergeConfig(config, {
        // Compose supplies the browser settings independently of the host's Vite session.
        envDir: '/home/openoxide',
        server: {
            host: '0.0.0.0',
            port: 5173,
            strictPort: true,
            origin: `http://127.0.0.1:${browserPort}`,
            cors: { origin: process.env.APP_URL },
            ws: {
                host: '127.0.0.1',
                clientPort: browserPort,
            },
        },
    }),
);
