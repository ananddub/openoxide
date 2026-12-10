import { Box, Code2, Container, Cpu, FileCode, Globe, Layers, type LucideIcon, Server } from 'lucide-react';
import type { Brand } from '../shared/BrandIcon';

export type PresetBuilder = 'NIXPACKS' | 'RAILPACK' | 'STATIC' | 'DOCKERFILE';

export interface FrameworkPreset {
    /** Matches the id the backend detects from an uploaded archive. */
    id: string;
    label: string;
    detail: string;
    brand: Brand;
    builder: PresetBuilder;
    install_command: string;
    build_command: string;
    start_command: string;
    publish_directory: string;
    port: number;
}

const brand = (slug: string, fallback: LucideIcon, extra: Partial<Brand> = {}): Brand => ({
    slug,
    fallback,
    ...extra,
});

const SERVE_DIST = 'npx serve -s dist -l 3000';

export const FRAMEWORK_PRESETS: FrameworkPreset[] = [
    {
        id: 'nextjs',
        label: 'Next.js',
        detail: 'React framework',
        brand: brand('nextjs', Layers, { dark: true }),
        builder: 'NIXPACKS',
        install_command: 'npm install',
        build_command: 'npm run build',
        start_command: 'npm run start',
        publish_directory: '',
        port: 3000,
    },
    {
        id: 'vite',
        label: 'Vite / React SPA',
        detail: 'Static single-page app',
        brand: brand('vite', Layers),
        builder: 'NIXPACKS',
        install_command: 'npm install',
        build_command: 'npm run build',
        start_command: SERVE_DIST,
        publish_directory: 'dist',
        port: 3000,
    },
    {
        id: 'astro',
        label: 'Astro',
        detail: 'Content-driven sites',
        brand: brand('astro', Layers, { dark: true }),
        builder: 'NIXPACKS',
        install_command: 'npm install',
        build_command: 'npm run build',
        start_command: SERVE_DIST,
        publish_directory: 'dist',
        port: 3000,
    },
    {
        id: 'nuxt',
        label: 'Nuxt',
        detail: 'Vue framework',
        brand: brand('nuxt', Layers),
        builder: 'NIXPACKS',
        install_command: 'npm install',
        build_command: 'npm run build',
        start_command: 'node .output/server/index.mjs',
        publish_directory: '',
        port: 3000,
    },
    {
        id: 'node',
        label: 'Node / Express',
        detail: 'Node.js server',
        brand: brand('nodejs', Server),
        builder: 'NIXPACKS',
        install_command: 'npm install',
        build_command: 'npm run build --if-present',
        start_command: 'npm start',
        publish_directory: '',
        port: 3000,
    },
    {
        id: 'bun',
        label: 'Bun',
        detail: 'Bun runtime',
        brand: brand('bun', Cpu),
        builder: 'NIXPACKS',
        install_command: 'bun install',
        build_command: 'bun run build',
        start_command: 'bun run start',
        publish_directory: '',
        port: 3000,
    },
    {
        id: 'fastapi',
        label: 'Python / FastAPI',
        detail: 'Python ASGI app',
        brand: brand('fastapi', Code2),
        builder: 'NIXPACKS',
        install_command: 'pip install -r requirements.txt',
        build_command: '',
        start_command: 'uvicorn main:app --host 0.0.0.0 --port 8000',
        publish_directory: '',
        port: 8000,
    },
    {
        id: 'django',
        label: 'Django',
        detail: 'Python web framework',
        brand: brand('django', Code2),
        builder: 'NIXPACKS',
        install_command: 'pip install -r requirements.txt',
        build_command: 'python manage.py collectstatic --noinput',
        start_command: 'python manage.py runserver 0.0.0.0:8000',
        publish_directory: '',
        port: 8000,
    },
    {
        id: 'go',
        label: 'Go',
        detail: 'Go module',
        brand: brand('go', Box),
        builder: 'NIXPACKS',
        install_command: 'go mod download',
        build_command: 'go build -o app .',
        start_command: './app',
        publish_directory: '',
        port: 8080,
    },
    {
        id: 'rust',
        label: 'Rust',
        detail: 'Cargo project',
        brand: brand('rust', Box, { dark: true }),
        builder: 'NIXPACKS',
        install_command: '',
        build_command: 'cargo build --release',
        start_command: '',
        publish_directory: '',
        port: 8080,
    },
    {
        id: 'laravel',
        label: 'PHP / Laravel',
        detail: 'PHP framework',
        brand: brand('laravel', FileCode),
        builder: 'NIXPACKS',
        install_command: 'composer install --no-dev --optimize-autoloader',
        build_command: 'npm install && npm run build',
        start_command: 'php artisan serve --host=0.0.0.0 --port=8000',
        publish_directory: '',
        port: 8000,
    },
    {
        id: 'rails',
        label: 'Ruby on Rails',
        detail: 'Ruby web framework',
        brand: brand('ruby-on-rails', FileCode),
        builder: 'NIXPACKS',
        install_command: 'bundle install',
        build_command: '',
        start_command: 'bundle exec rails server -b 0.0.0.0 -p 3000',
        publish_directory: '',
        port: 3000,
    },
    {
        id: 'spring',
        label: 'Java / Spring',
        detail: 'Maven or Gradle',
        brand: brand('spring', Server),
        builder: 'NIXPACKS',
        install_command: '',
        build_command: './mvnw -DskipTests package',
        start_command: 'java -jar target/*.jar',
        publish_directory: '',
        port: 8080,
    },
    {
        id: 'static',
        label: 'Static HTML',
        detail: 'Served with nginx',
        brand: brand('html5', Globe),
        builder: 'STATIC',
        install_command: '',
        build_command: '',
        start_command: '',
        publish_directory: '.',
        port: 80,
    },
    {
        id: 'dockerfile',
        label: 'Custom Dockerfile',
        detail: 'Build from your Dockerfile',
        brand: brand('docker', Container),
        builder: 'DOCKERFILE',
        install_command: '',
        build_command: '',
        start_command: '',
        publish_directory: '',
        port: 3000,
    },
];

export function frameworkPreset(id: string | null | undefined): FrameworkPreset | undefined {
    return FRAMEWORK_PRESETS.find((preset) => preset.id === id);
}
