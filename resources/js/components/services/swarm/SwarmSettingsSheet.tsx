import { dump, load } from 'js-yaml';
import { useEffect, useState } from 'react';
import { FieldErrorsContext } from './fields';
import { Button } from '../../ui/button';
import { YamlCodeEditor } from '../../lazy';
import { SettingsSheet } from '../SettingsSheet';
import { ConfirmDialog } from '../../ListKit';
import {
    EndpointSpecForm,
    HealthcheckForm,
    LabelsForm,
    LogDriverForm,
    ModeForm,
    NetworksForm,
    PlacementForm,
    ResourcesForm,
    RestartPolicyForm,
    StopGracePeriodForm,
    UlimitsForm,
    UpdateConfigForm,
} from './SwarmSectionForms';
import { SWARM_SECTIONS, type SwarmSectionId, type SwarmSettings } from './types';

export type SwarmSheetSection = SwarmSectionId | 'raw';

interface SwarmSettingsSheetProps {
    /** The one section this sheet edits, or `raw` for the whole document as YAML. */
    section: SwarmSheetSection;
    open: boolean;
    onOpenChange: (open: boolean) => void;
    value: SwarmSettings;
    onSave: (settings: SwarmSettings) => void;
    saving?: boolean;
    /** Server validation errors keyed by field path (`update_config.Order`). */
    errors?: Record<string, string>;
    /** Node label keys from the cluster, offered in the placement builder. */
    nodeLabels?: string[];
    /** Hostnames of nodes this service already runs on, offered in the placement builder. */
    nodeHostnames?: string[];
    /** Overlay networks the cluster already has, offered in the network picker. */
    knownNetworks?: string[];
    /** The service stores data on a volume, so overlapping old and new tasks are risky. */
    pinnedToVolume?: boolean;
}

function toYaml(settings: SwarmSettings) {
    return Object.keys(settings).length ? dump(settings, { lineWidth: 120, noRefs: true }) : '';
}

function fromYaml(text: string): { settings?: SwarmSettings; error?: string } {
    try {
        const parsed = text.trim() ? load(text) : {};
        if (parsed === null || typeof parsed !== 'object' || Array.isArray(parsed)) {
            return { error: 'Settings must be a mapping of section names.' };
        }
        return { settings: parsed as SwarmSettings };
    } catch (error) {
        return {
            error: error instanceof Error ? error.message.split('\n')[0] : 'Invalid YAML',
        };
    }
}

/** Errors no field showed inline, e.g. a path the form has no input for, so none is ever lost. */
function UnclaimedErrors({
    section,
    errors,
    shown,
}: {
    section: SwarmSheetSection;
    errors: Record<string, string>;
    shown: Set<string>;
}) {
    const rest = Object.entries(errors).filter(
        ([field]) => (section === 'raw' || field.split(/[.[]/)[0] === section) && !shown.has(field),
    );
    if (rest.length === 0) return null;
    return (
        <ul className="flex flex-col gap-1 rounded-lg border border-destructive/30 bg-destructive/5 px-3.5 py-2.5 text-xs text-destructive">
            {rest.map(([field, message]) => (
                <li key={field}>
                    <span className="font-mono">{field}</span>: {message}
                </li>
            ))}
        </ul>
    );
}

const valueAt = (root: unknown, path: string) =>
    path.split('.').reduce<unknown>((node, part) => (node as Record<string, unknown> | undefined)?.[part], root);

/** Drops the server errors whose field changed between `before` and `after`. */
function withoutEditedFields(errors: Record<string, string>, before: SwarmSettings, after: SwarmSettings) {
    const kept = Object.entries(errors).filter(
        ([path]) => JSON.stringify(valueAt(before, path)) === JSON.stringify(valueAt(after, path)),
    );
    return kept.length === Object.keys(errors).length ? errors : Object.fromEntries(kept);
}

/** Focused editor for a single Swarm option. Mount it fresh (via `key`) each time it opens. */
export function SwarmSettingsSheet({
    section,
    open,
    onOpenChange,
    value,
    onSave,
    saving,
    errors: serverErrors,
    nodeLabels,
    nodeHostnames,
    knownNetworks,
    pinnedToVolume,
}: SwarmSettingsSheetProps) {
    const [settings, setSettings] = useState<SwarmSettings>(value);
    const [raw, setRaw] = useState(() => toYaml(value));
    const [rawError, setRawError] = useState<string>();
    const [confirmDiscard, setConfirmDiscard] = useState(false);
    const [errors, setErrors] = useState<Record<string, string>>(serverErrors ?? {});

    useEffect(() => {
        setErrors(serverErrors ?? {});
    }, [serverErrors]);

    const meta = SWARM_SECTIONS.find((item) => item.id === section);
    const title = meta ? meta.label : 'Raw YAML';
    const description = meta ? meta.hint : 'Every Swarm option as YAML. Durations are nanoseconds.';

    const set =
        <K extends keyof SwarmSettings>(key: K) =>
        (next: SwarmSettings[K] | undefined) => {
            const copy = { ...settings };
            if (next === undefined) delete copy[key];
            else copy[key] = next;
            setErrors((current) => withoutEditedFields(current, settings, copy));
            setSettings(copy);
        };

    const save = () => {
        if (section !== 'raw') return onSave(settings);
        const result = fromYaml(raw);
        if (!result.settings) return setRawError(result.error);
        onSave(result.settings);
    };

    const dirty = section === 'raw' ? raw !== toYaml(value) : JSON.stringify(settings) !== JSON.stringify(value);
    const close = (next: boolean) => {
        if (!next && dirty) return setConfirmDiscard(true);
        onOpenChange(next);
    };

    // Fields claim the errors they show while rendering; the summary lists whatever is left.
    const fieldErrors = { errors, shown: new Set<string>() };

    return (
        <SettingsSheet
            open={open}
            onOpenChange={close}
            title={title}
            description={description}
            footer={
                <>
                    {dirty && <span className="text-xs text-muted-foreground">Unsaved changes</span>}
                    <Button onClick={save} disabled={saving}>
                        {saving ? 'Saving…' : 'Save'}
                    </Button>
                </>
            }
        >
            <FieldErrorsContext.Provider value={fieldErrors}>
                {section === 'healthcheck' && (
                    <HealthcheckForm value={settings.healthcheck} onChange={set('healthcheck')} />
                )}
                {section === 'restart_policy' && (
                    <RestartPolicyForm value={settings.restart_policy} onChange={set('restart_policy')} />
                )}
                {section === 'placement' && (
                    <PlacementForm
                        value={settings.placement}
                        nodeLabels={nodeLabels}
                        nodeHostnames={nodeHostnames}
                        onChange={set('placement')}
                    />
                )}
                {section === 'update_config' && (
                    <UpdateConfigForm
                        value={settings.update_config}
                        pinnedToVolume={pinnedToVolume}
                        onChange={set('update_config')}
                    />
                )}
                {section === 'rollback_config' && (
                    <UpdateConfigForm
                        section="rollback_config"
                        value={settings.rollback_config}
                        pinnedToVolume={pinnedToVolume}
                        onChange={set('rollback_config')}
                    />
                )}
                {section === 'mode' && <ModeForm value={settings.mode} onChange={set('mode')} />}
                {section === 'networks' && (
                    <NetworksForm
                        value={settings.networks}
                        onChange={set('networks')}
                        knownNetworks={knownNetworks}
                        detached={settings.detach_default_network ?? false}
                        onDetachedChange={(detach) => set('detach_default_network')(detach || undefined)}
                    />
                )}
                {section === 'labels' && <LabelsForm value={settings.labels} onChange={set('labels')} />}
                {section === 'stop_grace_period' && (
                    <StopGracePeriodForm value={settings.stop_grace_period} onChange={set('stop_grace_period')} />
                )}
                {section === 'endpoint_spec' && (
                    <EndpointSpecForm value={settings.endpoint_spec} onChange={set('endpoint_spec')} />
                )}
                {section === 'log_driver' && <LogDriverForm value={settings.log_driver} onChange={set('log_driver')} />}
                {section === 'ulimits' && <UlimitsForm value={settings.ulimits} onChange={set('ulimits')} />}
                {section === 'resources' && <ResourcesForm value={settings.resources} onChange={set('resources')} />}
                {section === 'raw' && (
                    <div className="flex min-h-0 flex-1 flex-col gap-2">
                        <YamlCodeEditor
                            value={raw}
                            onChange={(next) => {
                                setRaw(next);
                                setRawError(undefined);
                            }}
                            onSave={save}
                            language="yaml"
                            placeholder={'update_config:\n  Parallelism: 1\n  Order: start-first'}
                            className="min-h-80 flex-1"
                        />
                        {rawError && <p className="text-xs text-destructive">{rawError}</p>}
                    </div>
                )}
            </FieldErrorsContext.Provider>
            <UnclaimedErrors section={section} errors={errors} shown={fieldErrors.shown} />
            <ConfirmDialog
                open={confirmDiscard}
                onClose={() => setConfirmDiscard(false)}
                onConfirm={() => {
                    setConfirmDiscard(false);
                    onOpenChange(false);
                }}
                title="Discard changes?"
                description="Your unsaved changes to this setting will be lost."
                confirmLabel="Discard"
            />
        </SettingsSheet>
    );
}
