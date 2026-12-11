import { useAgentStore, type PendingPermission } from '../../store/agentStore';
import { acpRespondPermission, isTauriRuntime } from '../../ipc/client';
import type { PermissionDecision } from '../../ipc/contracts';

interface PermissionPromptCardProps {
  permission: PendingPermission;
}

export function PermissionPromptCard({ permission }: PermissionPromptCardProps) {
  const { clearPermission } = useAgentStore();

  async function decide(decision: PermissionDecision) {
    clearPermission(permission.requestId);
    if (isTauriRuntime()) {
      await acpRespondPermission(permission.tabId, permission.requestId, decision);
    }
  }

  return (
    <div
      className="p-2.5 hairline-all space-y-2 text-xs"
      style={{ backgroundColor: 'var(--bg-elevated)' }}
    >
      <div className="font-semibold uppercase tracking-wide text-[10px]" style={{ color: 'var(--ink-muted)' }}>
        Permission Request (Single-Use Only)
      </div>
      <div className="font-mono-code text-xs">{permission.summary}</div>
      <div className="flex gap-2">
        <button
          type="button"
          onClick={() => void decide('allow_once')}
          className="px-2.5 py-1 text-[11px] font-medium cursor-pointer"
          style={{ backgroundColor: 'var(--accent-primary)', color: 'var(--accent-ink)' }}
        >
          Allow Once
        </button>
        <button
          type="button"
          onClick={() => void decide('reject_once')}
          className="px-2.5 py-1 text-[11px] font-medium hairline-all cursor-pointer"
          style={{ color: 'var(--danger-ink)' }}
        >
          Reject Once
        </button>
      </div>
    </div>
  );
}
