import { Terminal, type IDisposable } from '@xterm/xterm';
import { FitAddon } from '@xterm/addon-fit';
import { SearchAddon } from '@xterm/addon-search';
import { WebLinksAddon } from '@xterm/addon-web-links';
import { WebglAddon } from '@xterm/addon-webgl';

export interface PooledTerminal {
  tabId: string;
  terminal: Terminal;
  fitAddon: FitAddon;
  searchAddon: SearchAddon;
  webglAddon: WebglAddon | null;
  mountedContainer: HTMLElement | null;
  visible: boolean;
  pinnedToBottom: boolean;
  onDataDisposable: IDisposable | null;
}

export interface WebGLPoolStats {
  totalInstances: number;
  attachedWebglCount: number;
  domFallbackActive: boolean;
  recentContextLosses: number;
}

const CONTEXT_LOSS_WINDOW_MS = 30_000;
const CONTEXT_LOSS_LIMIT = 2;

/**
 * Manages xterm.js v6 instances across tabs with strict WebGL resource discipline:
 * - Attaches `WebglAddon` ONLY to currently visible terminal panes.
 * - Explicitly `.dispose()`s `WebglAddon` on hide/detach while preserving JS scrollback.
 * - Trips a DOM-renderer fallback circuit breaker if `webglcontextlost` fires twice in 30s.
 * - Maintains `pinnedToBottom` per terminal to prevent TUI scroll jumps when user scrolls up.
 */
export class TerminalWebGLPool {
  private readonly instances = new Map<string, PooledTerminal>();
  private contextLossTimestamps: number[] = [];
  private domFallbackActive = false;

  getOrCreate(
    tabId: string,
    theme: { background: string; foreground: string; cursor: string },
  ): PooledTerminal {
    const existing = this.instances.get(tabId);
    if (existing) {
      existing.terminal.options.theme = theme;
      return existing;
    }

    const terminal = new Terminal({
      fontFamily: '"JetBrains Mono", "Cascadia Code", Consolas, monospace',
      fontSize: 13,
      lineHeight: 1.35,
      scrollback: 10_000,
      allowProposedApi: true,
      cursorBlink: false,
      theme,
    });

    const fitAddon = new FitAddon();
    const searchAddon = new SearchAddon();
    const webLinksAddon = new WebLinksAddon();

    terminal.loadAddon(fitAddon);
    terminal.loadAddon(searchAddon);
    terminal.loadAddon(webLinksAddon);

    const entry: PooledTerminal = {
      tabId,
      terminal,
      fitAddon,
      searchAddon,
      webglAddon: null,
      mountedContainer: null,
      visible: false,
      pinnedToBottom: true,
      onDataDisposable: null,
    };

    terminal.onScroll(() => {
      const buf = terminal.buffer.active;
      entry.pinnedToBottom = buf.viewportY >= buf.baseY - 1;
    });

    this.instances.set(tabId, entry);
    return entry;
  }

  /**
   * Writes raw PTY bytes while honoring `pinnedToBottom` so TUI redraws
   * never yank the viewport if the user scrolled up to inspect history.
   */
  writeBytes(tabId: string, bytes: Uint8Array): void {
    const entry = this.instances.get(tabId);
    if (!entry) return;
    const wasPinned = entry.pinnedToBottom;
    entry.terminal.write(bytes, () => {
      if (wasPinned && entry.pinnedToBottom) {
        entry.terminal.scrollToBottom();
      }
    });
  }

  /**
   * Binds a single `onData` handler per pooled terminal, disposing any previous
   * listener so unmounting/remounting `TerminalPane` never duplicates keystrokes.
   */
  bindInput(tabId: string, handler: (data: string) => void): void {
    const entry = this.instances.get(tabId);
    if (!entry) return;
    entry.onDataDisposable?.dispose();
    entry.onDataDisposable = entry.terminal.onData(handler);
  }

  /**
   * Mounts a terminal into a visible DOM container and attaches WebGL (if allowed by circuit breaker).
   * All other terminals automatically detach/dispose their WebglAddon to keep GPU contexts minimal.
   */
  setVisible(tabId: string, container: HTMLElement | null, isVisible: boolean): void {
    const entry = this.instances.get(tabId);
    if (!entry) return;

    if (!isVisible || !container) {
      entry.visible = false;
      this.disposeWebgl(entry);
      return;
    }

    // Dispose WebGL on any other hidden/non-active panes first.
    for (const other of this.instances.values()) {
      if (other.tabId !== tabId && other.webglAddon) {
        other.visible = false;
        this.disposeWebgl(other);
      }
    }

    if (!entry.mountedContainer) {
      container.replaceChildren();
      entry.terminal.open(container);
      entry.mountedContainer = container;
    } else if (entry.terminal.element && entry.terminal.element.parentElement !== container) {
      container.replaceChildren(entry.terminal.element);
      entry.mountedContainer = container;
    }

    entry.visible = true;
    this.attachWebglIfPermitted(entry);
    try {
      entry.fitAddon.fit();
    } catch {
      // Container may not have settled layout dimensions yet.
    }
  }

  fit(tabId: string): { cols: number; rows: number } | null {
    const entry = this.instances.get(tabId);
    if (!entry || !entry.visible) return null;
    try {
      entry.fitAddon.fit();
      return { cols: entry.terminal.cols, rows: entry.terminal.rows };
    } catch {
      return null;
    }
  }

  updateThemeAll(theme: { background: string; foreground: string; cursor: string }): void {
    for (const entry of this.instances.values()) {
      entry.terminal.options.theme = theme;
    }
  }

  destroy(tabId: string): void {
    const entry = this.instances.get(tabId);
    if (!entry) return;
    entry.onDataDisposable?.dispose();
    entry.onDataDisposable = null;
    this.disposeWebgl(entry);
    entry.terminal.dispose();
    this.instances.delete(tabId);
  }

  getStats(): WebGLPoolStats {
    const now = Date.now();
    this.contextLossTimestamps = this.contextLossTimestamps.filter(
      (ts) => now - ts <= CONTEXT_LOSS_WINDOW_MS,
    );
    let attachedWebglCount = 0;
    for (const entry of this.instances.values()) {
      if (entry.webglAddon) attachedWebglCount++;
    }
    return {
      totalInstances: this.instances.size,
      attachedWebglCount,
      domFallbackActive: this.domFallbackActive,
      recentContextLosses: this.contextLossTimestamps.length,
    };
  }

  private attachWebglIfPermitted(entry: PooledTerminal): void {
    if (this.domFallbackActive || entry.webglAddon || !entry.visible) {
      return;
    }
    try {
      const addon = new WebglAddon();
      addon.onContextLoss(() => {
        this.recordContextLoss(entry);
      });
      entry.terminal.loadAddon(addon);
      entry.webglAddon = addon;
    } catch {
      // WebGL unavailable in environment -> silently stay on DOM renderer.
      this.domFallbackActive = true;
    }
  }

  private disposeWebgl(entry: PooledTerminal): void {
    if (entry.webglAddon) {
      try {
        entry.webglAddon.dispose();
      } catch {
        // Ignore disposal race if WebGL context already lost.
      }
      entry.webglAddon = null;
    }
  }

  private recordContextLoss(entry: PooledTerminal): void {
    this.disposeWebgl(entry);
    const now = Date.now();
    this.contextLossTimestamps = this.contextLossTimestamps.filter(
      (ts) => now - ts <= CONTEXT_LOSS_WINDOW_MS,
    );
    this.contextLossTimestamps.push(now);

    if (this.contextLossTimestamps.length >= CONTEXT_LOSS_LIMIT) {
      this.domFallbackActive = true;
    }
  }
}

export const terminalWebGLPool = new TerminalWebGLPool();
