import '../css/app.css';
import { createInertiaApp, router } from '@inertiajs/react';
import { configureEcho } from '@laravel/echo-react';
import { AppShell } from './components/AppShell';
import { installTitleTooltips } from './components/ui/tooltip';
import { errorMessage } from './lib/errorMessage';
import { toast } from './lib/toast';

installTitleTooltips();

const reverbKey = import.meta.env.VITE_REVERB_APP_KEY;

if (reverbKey) {
    // Reverb is proxied through the panel's own origin (`/app/*`), so the browser needs no other port.
    const secure = window.location.protocol === 'https:';
    const port = Number(window.location.port || (secure ? 443 : 80));

    configureEcho({
        broadcaster: 'reverb',
        namespace: false,
        key: reverbKey,
        wsHost: window.location.hostname,
        wsPort: port,
        wssPort: port,
        forceTLS: secure,
        enabledTransports: ['ws', 'wss'],
    });
}

void createInertiaApp({
    serverHead: true,
    progress: {
        color: '#F53003',
    },
    layout: (name) => {
        if (name.startsWith('auth/') || name === 'Welcome' || name === 'Error') {
            return undefined;
        }
        return AppShell;
    },
});

router.on('httpException', (event) => {
    if (event.detail.response.status !== 409 && event.detail.response.status !== 502) {
        return;
    }
    const message = errorMessage(event.detail.response.data);
    if (message) {
        event.preventDefault();
        toast.error(message);
    }
});

if (import.meta.env.DEV && typeof document !== 'undefined') {
    document.addEventListener('laravel:restarted', (event) => {
        event.preventDefault();
        router.reload();
    });
}
