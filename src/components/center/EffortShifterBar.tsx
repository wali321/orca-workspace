import { useState } from 'react';
import { useAgentStore, type UiAcpSession } from '../../store/agentStore';
import { useWorkspaceStore } from '../../store/workspaceStore';
import { acpApplyEffortPreset, formatIpcError, isTauriRuntime } from '../../ipc/client';

interface EffortShifterBarProps {
  session: UiAcpSession;
}

export function EffortShifterBar({ session }: EffortShifterBarProps) {
  const { presets, upsertSession, applyStreamEvent } = useAgentStore();
  const { setErrorBanner } = useWorkspaceStore();
  const [manualPlanner, setManualPlanner] = useState('');
  const [manualExecutor, setManualExecutor] = useState('');
  const [showManual, setShowManual] = useState(false);
  const [switching, setSwitching] = useState(false);

  async function applyPreset(presetId: string, forceManual = false) {
    const prevPreset = session.effortPresetId;
    // Instant optimistic highlight so the button responds in 0ms
    upsertSession({ ...session, effortPresetId: presetId });
    setErrorBanner(null);

    if (!isTauriRuntime() || session.booting) {
      return;
    }

    setSwitching(true);
    try {
      const updated = await acpApplyEffortPreset(
        {
          tabId: session.tabId,
          presetId,
          manualPlanner: forceManual ? manualPlanner.trim() || undefined : undefined,
          manualExecutor: forceManual ? manualExecutor.trim() || undefined : undefined,
        },
        applyStreamEvent,
      );
      upsertSession(updated);
    } catch (err) {
      upsertSession({ ...session, effortPresetId: prevPreset });
      setErrorBanner(`Effort Shifter failed: ${formatIpcError(err)}`);
    } finally {
      setSwitching(false);
    }
  }

  return (
    <div
      className="px-2.5 py-1 hairline-b space-y-1.5 select-none"
      style={{ backgroundColor: 'var(--bg-rail)' }}
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex flex-wrap items-center gap-1">
          <span
            className="text-[10px] font-semibold uppercase tracking-wider mr-1"
            style={{ color: 'var(--ink-muted)' }}
          >
            Effort Shifter
          </span>
          {presets.map((preset) => {
            const active = (session.effortPresetId ?? 'deep-plan') === preset.id;
            return (
              <button
                key={preset.id}
                type="button"
                disabled={switching}
                onClick={() => void applyPreset(preset.id, false)}
                title={`Planner: ${preset.plannerSpec} | Executor: ${preset.executorSpec}`}
                className="px-2 py-0.5 text-[11px] whitespace-nowrap hairline-all cursor-pointer disabled:opacity-50"
                style={{
                  backgroundColor: active ? 'var(--accent-primary)' : 'var(--bg-surface)',
                  color: active ? 'var(--accent-ink)' : 'var(--ink-primary)',
                }}
              >
                {preset.label}
              </button>
            );
          })}
          {switching && (
            <span className="ml-1 text-[10px]" style={{ color: 'var(--status-amber)' }}>
              Switching...
            </span>
          )}
        </div>

        <button
          type="button"
          onClick={() => setShowManual((v) => !v)}
          className="text-[11px] underline cursor-pointer"
          style={{ color: 'var(--ink-secondary)' }}
        >
          {showManual ? 'Hide Manual' : 'Manual Planner/Executor'}
        </button>
      </div>

      {showManual && (
        <div className="flex flex-wrap items-center gap-1.5 pt-1">
          <input
            type="text"
            value={manualPlanner}
            onChange={(e) => setManualPlanner(e.target.value)}
            placeholder="Planner (e.g. gemini-4-carbon:xhigh)"
            className="flex-1 min-w-44 px-2 py-1 text-[11px] font-mono-code hairline-all outline-none"
            style={{ backgroundColor: 'var(--bg-surface)', color: 'var(--ink-primary)' }}
          />
          <input
            type="text"
            value={manualExecutor}
            onChange={(e) => setManualExecutor(e.target.value)}
            placeholder="Executor (e.g. gemini-4-hydrogen:medium)"
            className="flex-1 min-w-44 px-2 py-1 text-[11px] font-mono-code hairline-all outline-none"
            style={{ backgroundColor: 'var(--bg-surface)', color: 'var(--ink-primary)' }}
          />
          <button
            type="button"
            disabled={switching}
            onClick={() => void applyPreset(session.effortPresetId ?? 'deep-plan', true)}
            className="px-2.5 py-1 text-[11px] font-medium cursor-pointer"
            style={{ backgroundColor: 'var(--accent-primary)', color: 'var(--accent-ink)' }}
          >
            Hot-Swap
          </button>
        </div>
      )}
    </div>
  );
}
