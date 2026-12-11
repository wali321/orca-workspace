import { memo, useEffect, useMemo, useState } from 'react';
import { PatchDiff, type DiffLineAnnotation } from '@pierre/diffs/react';
import { useWorkspaceStore } from '../../store/workspaceStore';
import { useAgentStore } from '../../store/agentStore';
import {
  annotationCompileAndSend,
  annotationDelete,
  annotationList,
  annotationUpsert,
  formatIpcError,
  gitDiff,
  gitStatus,
  isTauriRuntime,
} from '../../ipc/client';
import type { DiffSide, ReviewAnnotationDto } from '../../ipc/contracts';

interface HunkBound {
  oldStart: number;
  oldEnd: number;
  newStart: number;
  newEnd: number;
}

function parsePatchBounds(patch: string): HunkBound[] {
  const bounds: HunkBound[] = [];
  const regex = /^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@/gm;
  let match: RegExpExecArray | null;
  while ((match = regex.exec(patch)) !== null) {
    const oldStart = Number(match[1] ?? 1);
    const oldCount = Number(match[2] ?? 1);
    const newStart = Number(match[3] ?? 1);
    const newCount = Number(match[4] ?? 1);
    bounds.push({
      oldStart,
      oldEnd: oldStart + Math.max(oldCount, 1) - 1,
      newStart,
      newEnd: newStart + Math.max(newCount, 1) - 1,
    });
  }
  return bounds;
}

function isWithinBounds(ann: ReviewAnnotationDto, bounds: HunkBound[]): boolean {
  return bounds.some((b) =>
    ann.side === 'old'
      ? ann.startLine >= b.oldStart && ann.endLine <= b.oldEnd
      : ann.startLine >= b.newStart && ann.endLine <= b.newEnd,
  );
}

interface DiffReviewPaneProps {
  width: number;
}

export const DiffReviewPane = memo(function DiffReviewPane({ width }: DiffReviewPaneProps) {
  const {
    theme,
    selectedWorktreeId,
    gitStatusByWorktree,
    selectedDiffFile,
    activeDiff,
    setGitStatus,
    setSelectedDiffFile,
    setActiveDiff,
    setErrorBanner,
  } = useWorkspaceStore();
  const { activeAgentTabId, appendUserMessage } = useAgentStore();

  const [diffStyle, setDiffStyle] = useState<'split' | 'unified'>('unified');
  const [annotations, setAnnotations] = useState<ReviewAnnotationDto[]>([]);
  const [side, setSide] = useState<DiffSide>('new');
  const [startLine, setStartLine] = useState('1');
  const [endLine, setEndLine] = useState('1');
  const [draftText, setDraftText] = useState('');
  const [sending, setSending] = useState(false);

  const status = selectedWorktreeId ? gitStatusByWorktree[selectedWorktreeId] : null;

  useEffect(() => {
    if (!selectedWorktreeId || !isTauriRuntime()) {
      setAnnotations([]);
      return;
    }
    void annotationList(selectedWorktreeId)
      .then(setAnnotations)
      .catch((err) => setErrorBanner(formatIpcError(err)));
  }, [selectedWorktreeId, setErrorBanner]);

  const validFileAnnotations = useMemo<DiffLineAnnotation<ReviewAnnotationDto>[]>(() => {
    if (!activeDiff || !selectedDiffFile) return [];
    const bounds = parsePatchBounds(activeDiff.patch);
    return annotations
      .filter(
        (a) =>
          !a.resolved &&
          a.filePath === selectedDiffFile &&
          isWithinBounds(a, bounds),
      )
      .map((a) => ({
        side: a.side === 'old' ? 'deletions' : 'additions',
        lineNumber: a.startLine,
        metadata: a,
      }));
  }, [annotations, activeDiff, selectedDiffFile]);

  const unresolvedCount = annotations.filter((a) => !a.resolved).length;

  async function refreshStatus() {
    if (!selectedWorktreeId || !isTauriRuntime()) return;
    try {
      const next = await gitStatus(selectedWorktreeId);
      setGitStatus(selectedWorktreeId, next);
    } catch (err) {
      setErrorBanner(formatIpcError(err));
    }
  }

  async function openDiff(filePath: string) {
    if (!selectedWorktreeId || !isTauriRuntime()) return;
    setSelectedDiffFile(filePath);
    try {
      const diff = await gitDiff(selectedWorktreeId, filePath, false);
      setActiveDiff(diff);
    } catch (err) {
      setErrorBanner(formatIpcError(err));
    }
  }

  async function handleSaveAnnotation(e: React.FormEvent) {
    e.preventDefault();
    if (!selectedWorktreeId || !selectedDiffFile || !draftText.trim() || !isTauriRuntime()) {
      return;
    }
    const sLine = Math.max(1, Number.parseInt(startLine, 10) || 1);
    const eLine = Math.max(sLine, Number.parseInt(endLine, 10) || sLine);
    try {
      await annotationUpsert({
        worktreeId: selectedWorktreeId,
        filePath: selectedDiffFile,
        side,
        startLine: sLine,
        endLine: eLine,
        baseSha: activeDiff?.baseSha || 'HEAD',
        draftText: draftText.trim(),
      });
      const updated = await annotationList(selectedWorktreeId);
      setAnnotations(updated);
      setDraftText('');
    } catch (err) {
      setErrorBanner(formatIpcError(err));
    }
  }

  async function handleDeleteAnnotation(id: string) {
    if (!selectedWorktreeId || !isTauriRuntime()) return;
    try {
      await annotationDelete(id);
      setAnnotations(await annotationList(selectedWorktreeId));
    } catch (err) {
      setErrorBanner(formatIpcError(err));
    }
  }

  async function handleSendReviewComments() {
    if (!selectedWorktreeId || !activeAgentTabId || !isTauriRuntime()) return;
    setSending(true);
    setErrorBanner(null);
    try {
      await annotationCompileAndSend(selectedWorktreeId, activeAgentTabId);
      appendUserMessage(
        activeAgentTabId,
        `[Dispatched ${unresolvedCount} inline diff review comment(s) to agent]`,
      );
      setAnnotations(await annotationList(selectedWorktreeId));
    } catch (err) {
      setErrorBanner(formatIpcError(err));
    } finally {
      setSending(false);
    }
  }

  return (
    <section
      className="flex h-full shrink-0 flex-col"
      style={{ width, backgroundColor: 'var(--bg-surface)' }}
    >
      <div
        className="flex h-7 items-center justify-between gap-1.5 px-2.5 hairline-b"
        style={{ backgroundColor: 'var(--bg-elevated)' }}
      >
        <span className="text-[11px] font-bold uppercase tracking-wider">
          DIFF REVIEW
        </span>
        <div className="flex items-center gap-1">
          <button
            type="button"
            onClick={() => setDiffStyle((s) => (s === 'unified' ? 'split' : 'unified'))}
            className="px-2 py-0.5 text-[11px] hairline-all cursor-pointer"
            style={{ backgroundColor: 'var(--bg-rail)' }}
          >
            {diffStyle === 'unified' ? 'Split' : 'Stacked'}
          </button>
          <button
            type="button"
            onClick={() => void refreshStatus()}
            className="px-2 py-0.5 text-[11px] hairline-all cursor-pointer"
            style={{ backgroundColor: 'var(--bg-rail)' }}
          >
            Refresh
          </button>
        </div>
      </div>

      <div className="max-h-36 overflow-y-auto hairline-b">
        {!selectedWorktreeId ? (
          <div className="p-3 text-xs" style={{ color: 'var(--ink-muted)' }}>
            Select a worktree to inspect changes.
          </div>
        ) : !status || status.entries.length === 0 ? (
          <div className="p-3 text-xs" style={{ color: 'var(--ink-muted)' }}>
            Working tree clean.
          </div>
        ) : (
          <div className="divide-y" style={{ borderColor: 'var(--border-hairline)' }}>
            {status.entries.map((entry) => {
              const active = entry.path === selectedDiffFile;
              return (
                <button
                  key={entry.path}
                  type="button"
                  onClick={() => void openDiff(entry.path)}
                  className="flex w-full items-center justify-between px-3 py-1.5 text-left text-xs font-mono-code cursor-pointer"
                  style={{
                    backgroundColor: active ? 'var(--bg-active)' : 'transparent',
                  }}
                >
                  <span className="truncate">{entry.path}</span>
                  <span className="ml-2 shrink-0 text-[11px]" style={{ color: 'var(--ink-muted)' }}>
                    {entry.untracked ? '??' : `${entry.indexStatus}${entry.worktreeStatus}`}
                  </span>
                </button>
              );
            })}
          </div>
        )}
      </div>

      <div className="min-h-0 flex-1 overflow-auto p-2">
        {activeDiff && activeDiff.patch.trim().length > 0 ? (
          <PatchDiff<ReviewAnnotationDto>
            patch={activeDiff.patch}
            disableWorkerPool={true}
            options={{
              diffStyle,
              themeType: theme,
            }}
            lineAnnotations={validFileAnnotations}
            renderAnnotation={(ann) => (
              <div
                className="my-1 flex items-center justify-between gap-2 px-2.5 py-1.5 text-xs hairline-all"
                style={{ backgroundColor: 'var(--bg-rail)', color: 'var(--ink-primary)' }}
              >
                <span className="whitespace-pre-wrap">
                  [L{ann.metadata.startLine}–{ann.metadata.endLine}] {ann.metadata.draftText}
                </span>
                <button
                  type="button"
                  onClick={() => void handleDeleteAnnotation(ann.metadata.id)}
                  className="text-[10px] cursor-pointer"
                  style={{ color: 'var(--danger-ink)' }}
                >
                  Remove
                </button>
              </div>
            )}
          />
        ) : (
          <div className="p-2 text-xs" style={{ color: 'var(--ink-muted)' }}>
            Select a modified file to inspect its patch via `@pierre/diffs` and attach inline review comments.
          </div>
        )}
      </div>

      {selectedDiffFile && (
        <form onSubmit={handleSaveAnnotation} className="p-2.5 hairline-t space-y-1.5">
          <div className="flex items-center gap-1.5 text-[11px]">
            <select
              value={side}
              onChange={(e) => setSide(e.target.value as DiffSide)}
              className="px-1.5 py-0.5 hairline-all"
              style={{ backgroundColor: 'var(--bg-elevated)', color: 'var(--ink-primary)' }}
            >
              <option value="new">new</option>
              <option value="old">old</option>
            </select>
            <input
              type="number"
              min={1}
              value={startLine}
              onChange={(e) => setStartLine(e.target.value)}
              className="w-16 px-1.5 py-0.5 font-mono-code hairline-all"
              style={{ backgroundColor: 'var(--bg-elevated)', color: 'var(--ink-primary)' }}
              placeholder="Start"
            />
            <span>–</span>
            <input
              type="number"
              min={1}
              value={endLine}
              onChange={(e) => setEndLine(e.target.value)}
              className="w-16 px-1.5 py-0.5 font-mono-code hairline-all"
              style={{ backgroundColor: 'var(--bg-elevated)', color: 'var(--ink-primary)' }}
              placeholder="End"
            />
          </div>
          <div className="flex gap-1.5">
            <input
              type="text"
              value={draftText}
              onChange={(e) => setDraftText(e.target.value)}
              placeholder="Add inline review note..."
              className="min-w-0 flex-1 px-2 py-1 text-xs hairline-all outline-none"
              style={{ backgroundColor: 'var(--bg-elevated)', color: 'var(--ink-primary)' }}
            />
            <button
              type="submit"
              className="px-2.5 py-1 text-xs hairline-all cursor-pointer"
              style={{ backgroundColor: 'var(--bg-rail)' }}
            >
              Add
            </button>
          </div>
        </form>
      )}

      <div className="flex items-center justify-between px-3 py-2 hairline-t">
        <span className="text-[11px]" style={{ color: 'var(--ink-muted)' }}>
          {unresolvedCount} unresolved comment{unresolvedCount === 1 ? '' : 's'}
        </span>
        <button
          type="button"
          disabled={sending || unresolvedCount === 0 || !activeAgentTabId}
          onClick={() => void handleSendReviewComments()}
          className="px-2.5 py-1 text-xs font-medium cursor-pointer disabled:opacity-40"
          style={{ backgroundColor: 'var(--accent-primary)', color: 'var(--accent-ink)' }}
        >
          Send Review Comments to Agent
        </button>
      </div>
    </section>
  );
});
