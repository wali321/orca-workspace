import { memo, useEffect, useMemo, useRef, useState } from 'react';

export interface PaletteCommand {
  id: string;
  group: string;
  label: string;
  shortcut?: string;
  run: () => void;
}

interface CommandPaletteProps {
  open: boolean;
  commands: PaletteCommand[];
  onClose: () => void;
}

export const CommandPalette = memo(function CommandPalette({
  open,
  commands,
  onClose,
}: CommandPaletteProps) {
  const [query, setQuery] = useState('');
  const [selectedIdx, setSelectedIdx] = useState(0);
  const inputRef = useRef<HTMLInputElement | null>(null);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return commands;
    return commands.filter(
      (c) =>
        c.label.toLowerCase().includes(q) ||
        c.group.toLowerCase().includes(q) ||
        (c.shortcut?.toLowerCase().includes(q) ?? false),
    );
  }, [commands, query]);

  useEffect(() => {
    if (open) {
      setQuery('');
      setSelectedIdx(0);
      window.setTimeout(() => inputRef.current?.focus(), 0);
    }
  }, [open]);

  useEffect(() => {
    if (selectedIdx >= filtered.length) {
      setSelectedIdx(Math.max(0, filtered.length - 1));
    }
  }, [filtered.length, selectedIdx]);

  if (!open) return null;

  function handleKeyDown(e: React.KeyboardEvent) {
    if (e.key === 'Escape') {
      e.preventDefault();
      onClose();
    } else if (e.key === 'ArrowDown') {
      e.preventDefault();
      setSelectedIdx((i) => (filtered.length === 0 ? 0 : (i + 1) % filtered.length));
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      setSelectedIdx((i) =>
        filtered.length === 0 ? 0 : (i - 1 + filtered.length) % filtered.length,
      );
    } else if (e.key === 'Enter') {
      e.preventDefault();
      const cmd = filtered[selectedIdx];
      if (cmd) {
        onClose();
        cmd.run();
      }
    }
  }

  return (
    <div
      className="fixed inset-0 z-50 flex items-start justify-center pt-16"
      style={{ backgroundColor: 'rgba(0, 0, 0, 0.55)' }}
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div
        className="w-[540px] max-w-[92vw] hairline-all flex flex-col"
        style={{ backgroundColor: 'var(--bg-surface)', color: 'var(--ink-primary)' }}
        onKeyDown={handleKeyDown}
      >
        <div
          className="flex items-center gap-2 px-3 py-2 hairline-b"
          style={{ backgroundColor: 'var(--bg-elevated)' }}
        >
          <span className="text-[11px] font-semibold" style={{ color: 'var(--status-blue)' }}>
            &gt;
          </span>
          <input
            ref={inputRef}
            type="text"
            value={query}
            onChange={(e) => {
              setQuery(e.target.value);
              setSelectedIdx(0);
            }}
            placeholder="Type a command, tab, or preset... (↑/↓ Enter Esc)"
            className="min-w-0 flex-1 bg-transparent text-xs outline-none"
            style={{ color: 'var(--ink-primary)' }}
          />
          <span className="text-[10px]" style={{ color: 'var(--ink-muted)' }}>
            ESC
          </span>
        </div>

        <div className="max-h-72 overflow-y-auto">
          {filtered.length === 0 ? (
            <div className="px-3 py-4 text-xs" style={{ color: 'var(--ink-muted)' }}>
              No matching commands.
            </div>
          ) : (
            filtered.map((cmd, idx) => {
              const active = idx === selectedIdx;
              return (
                <button
                  key={cmd.id}
                  type="button"
                  onMouseEnter={() => setSelectedIdx(idx)}
                  onClick={() => {
                    onClose();
                    cmd.run();
                  }}
                  className="flex w-full items-center justify-between px-3 py-1.5 text-left text-xs cursor-pointer hairline-b"
                  style={{
                    backgroundColor: active ? 'var(--bg-elevated)' : 'transparent',
                    borderColor: 'var(--border-hairline)',
                  }}
                >
                  <div className="flex items-center gap-2 min-w-0">
                    <span
                      className="text-[10px] uppercase shrink-0"
                      style={{ color: active ? 'var(--status-blue)' : 'var(--ink-muted)' }}
                    >
                      [{cmd.group}]
                    </span>
                    <span className="truncate">{cmd.label}</span>
                  </div>
                  {cmd.shortcut && (
                    <span
                      className="ml-2 shrink-0 px-1.5 py-0.5 text-[10px] hairline-all"
                      style={{ color: 'var(--ink-muted)', backgroundColor: 'var(--bg-canvas)' }}
                    >
                      {cmd.shortcut}
                    </span>
                  )}
                </button>
              );
            })
          )}
        </div>
      </div>
    </div>
  );
});
