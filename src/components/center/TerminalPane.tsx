import { memo, useEffect, useRef } from 'react';
import '@xterm/xterm/css/xterm.css';
import { terminalWebGLPool } from './TerminalWebGLPool';
import { isTauriRuntime, tabResizePty, tabWritePty } from '../../ipc/client';
import type { ThemeMode } from '../../store/workspaceStore';

interface TerminalPaneProps {
  tabId: string;
  visible: boolean;
  theme: ThemeMode;
}

function getTerminalTheme(theme: ThemeMode) {
  if (theme === 'dark') {
    return { background: '#0D0F12', foreground: '#E6EDF3', cursor: '#3FB950' };
  }
  return { background: '#FAF7F0', foreground: '#111811', cursor: '#1E4D3B' };
}

export const TerminalPane = memo(function TerminalPane({ tabId, visible, theme }: TerminalPaneProps) {
  const containerRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    terminalWebGLPool.getOrCreate(tabId, getTerminalTheme(theme));
    terminalWebGLPool.bindInput(tabId, (data) => {
      if (isTauriRuntime()) {
        void tabWritePty(tabId, data);
      }
    });

    terminalWebGLPool.setVisible(tabId, containerRef.current, visible);

    if (visible && containerRef.current) {
      const dims = terminalWebGLPool.fit(tabId);
      if (dims && isTauriRuntime()) {
        void tabResizePty(tabId, dims.cols, dims.rows);
      }

      const observer = new ResizeObserver(() => {
        const nextDims = terminalWebGLPool.fit(tabId);
        if (nextDims && isTauriRuntime()) {
          void tabResizePty(tabId, nextDims.cols, nextDims.rows);
        }
      });
      observer.observe(containerRef.current);

      return () => {
        observer.disconnect();
        terminalWebGLPool.setVisible(tabId, null, false);
      };
    }

    return () => {
      terminalWebGLPool.setVisible(tabId, null, false);
    };
  }, [tabId, visible, theme]);

  return (
    <div
      ref={containerRef}
      className="h-full w-full overflow-hidden p-2"
      style={{ backgroundColor: 'var(--term-bg)' }}
    />
  );
});
