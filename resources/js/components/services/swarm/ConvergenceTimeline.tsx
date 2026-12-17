import { CheckCircle2, CircleDashed, RotateCcw, XCircle } from 'lucide-react';
import { cn } from '../../../lib/utils';

export interface ConvergenceStep {
    state: string;
    running: number;
    total: number;
}

export interface Convergence {
    steps: ConvergenceStep[];
    outcome: 'converging' | 'completed' | 'rolled_back' | 'failed';
}

/** Reads the `Convergence <state>: n/m tasks running` lines a Swarm deployment logs while it rolls out. */
export function parseConvergence(logs: string): Convergence | null {
    const steps: ConvergenceStep[] = [];
    for (const match of logs.matchAll(/Convergence ([a-z_]+): (\d+)\/(\d+) tasks running/g)) {
        const step = {
            state: match[1],
            running: Number(match[2]),
            total: Number(match[3]),
        };
        const last = steps[steps.length - 1];
        if (!last || last.state !== step.state || last.running !== step.running || last.total !== step.total) {
            steps.push(step);
        }
    }
    if (steps.length === 0 && !/Swarm service .* converged/.test(logs)) return null;
    const outcome = /Swarm service .* converged/.test(logs)
        ? 'completed'
        : /rolled back|rollback_completed/i.test(logs)
          ? 'rolled_back'
          : /Swarm service update (paused|did not finish)|Swarm cannot place/.test(logs)
            ? 'failed'
            : 'converging';
    return { steps, outcome };
}

const OUTCOME = {
    converging: {
        label: 'Converging',
        icon: CircleDashed,
        tone: 'text-amber-600 dark:text-amber-400',
    },
    completed: {
        label: 'Converged',
        icon: CheckCircle2,
        tone: 'text-emerald-600 dark:text-emerald-400',
    },
    rolled_back: {
        label: 'Rolled back',
        icon: RotateCcw,
        tone: 'text-red-600 dark:text-red-400',
    },
    failed: {
        label: 'Failed',
        icon: XCircle,
        tone: 'text-red-600 dark:text-red-400',
    },
} as const;

/** A strip above the deployment log: the Swarm update states seen so far and how the rollout ended. */
export function ConvergenceTimeline({ logs }: { logs: string }) {
    const convergence = parseConvergence(logs);
    if (!convergence) return null;
    const { label, icon: Icon, tone } = OUTCOME[convergence.outcome];

    return (
        <div
            className="flex flex-wrap items-center gap-2 border-b border-border px-4 py-2 text-xs"
            data-testid="convergence"
        >
            <span className={cn('inline-flex items-center gap-1.5 font-medium', tone)}>
                <Icon className="size-3.5" />
                {label}
            </span>
            <ol className="flex flex-wrap items-center gap-1.5">
                {convergence.steps.map((step, index) => (
                    <li
                        key={index}
                        className="rounded-full bg-muted px-2 py-0.5 font-mono text-[11px] text-muted-foreground"
                    >
                        {step.state} {step.running}/{step.total}
                    </li>
                ))}
            </ol>
        </div>
    );
}
