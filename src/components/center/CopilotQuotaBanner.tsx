import { useAgentStore } from '../../store/agentStore';
import { copilotRerouteToAgy, isTauriRuntime } from '../../ipc/client';
import type { WorktreeDto } from '../../ipc/contracts';

interface CopilotQuotaBannerProps {
  worktree: WorktreeDto | null;
}

export function CopilotQuotaBanner({ worktree }: CopilotQuotaBannerProps) {
  const {
    quotaStatus,
    lastFailedCopilotPrompt,
    upsertSession,
    applyStreamEvent,
    setLastFailedCopilotPrompt,
  } = useAgentStore();

  if (!quotaStatus) return null;
  if (!quotaStatus.warningActive && !quotaStatus.circuitOpen && !lastFailedCopilotPrompt) {
    return null;
  }

  async function handleReroute() {
    if (!worktree || !lastFailedCopilotPrompt || !isTauriRuntime()) return;
    const session = await copilotRerouteToAgy(
      {
        worktreeId: worktree.id,
        cwd: worktree.canonicalPath,
        prompt: lastFailedCopilotPrompt,
        effortPresetId: 'deep-plan',
      },
      applyStreamEvent,
    );
    upsertSession(session);
    setLastFailedCopilotPrompt(null);
  }

  return (
    <div
      className="flex items-center justify-between gap-2 px-3 py-1.5 text-xs hairline-b"
      style={{ backgroundColor: 'var(--danger-bg)', color: 'var(--danger-ink)' }}
    >
      <div className="min-w-0">
        {quotaStatus.circuitOpen ? (
          <span>
            Copilot Quota Circuit Breaker open ({quotaStatus.remainingCooldownSecs}s cooldown).
          </span>
        ) : (
          <span>
            Copilot Free-tier usage at {Math.round(quotaStatus.usagePct)}% ({quotaStatus.windowRequests}/
            {quotaStatus.quotaLimit}). Keep Copilot prompts compact (&le;16 KB).
          </span>
        )}
      </div>
      {lastFailedCopilotPrompt && worktree && (
        <button
          type="button"
          onClick={() => void handleReroute()}
          className="shrink-0 px-2.5 py-0.5 text-[11px] font-semibold cursor-pointer"
          style={{ backgroundColor: 'var(--accent-primary)', color: 'var(--accent-ink)' }}
        >
          Reroute Task to agy
        </button>
      )}
    </div>
  );
}
