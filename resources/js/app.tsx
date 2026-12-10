import '../css/app.css';
import { createInertiaApp, router } from '@inertiajs/react';
import { configureEcho } from '@laravel/echo-react';
import { AppShell } from './components/AppShell';
import { errorMessage } from './lib/errorMessage';
import { toast } from './lib/toast';

const reverbKey = import.meta.env.VITE_REVERB_APP_KEY;

if (reverbKey) {
    const reverbPort = import.meta.env.VITE_REVERB_PORT;

    configureEcho({
        broadcaster: 'reverb',
        namespace: false,
        key: reverbKey,
        wsHost: import.meta.env.VITE_REVERB_HOST,
        wsPort: reverbPort ? Number(reverbPort) : 80,
        wssPort: reverbPort ? Number(reverbPort) : 443,
        forceTLS: (import.meta.env.VITE_REVERB_SCHEME ?? 'https') === 'https',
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
