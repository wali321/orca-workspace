import { memo, useEffect, useRef, useState } from 'react';
import type { AgentTownEntity } from '../ipc/contracts';
import { agentTownSnapshot, agentTownSubscribe, isTauriRuntime } from '../ipc/client';
import type { ThemeMode } from '../store/workspaceStore';
import type { BuildingDef } from '../town/layout';
import { WORLD_H, WORLD_W, townSimulation, type TownHitResult } from '../town/engine';

interface AgentTownViewProps {
  visible: boolean;
  theme: ThemeMode;
  onFocusAgent: (entity: AgentTownEntity) => void;
  onFocusBuilding: (building: BuildingDef) => void;
}

const TARGET_FPS = 30;
const FRAME_INTERVAL_MS = 1000 / TARGET_FPS;

/**
 * ChaiLabs-style 2D HTML5 Canvas Agent Activity Town.
 * - Uses ONLY standard 2D Canvas (`imageSmoothingEnabled = false`), NEVER WebGL.
 * - Immediately cancels `requestAnimationFrame` when hidden (0% CPU).
 */
export const AgentTownView = memo(function AgentTownView({
  visible,
  theme,
  onFocusAgent,
  onFocusBuilding,
}: AgentTownViewProps) {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const hoveredRef = useRef<TownHitResult>(null);

  const [simDemo, setSimDemo] = useState<boolean>(() => !isTauriRuntime());
  const [counts, setCounts] = useState({ working: 0, idle: 0, waiting: 0 });
  const [tooltip, setTooltip] = useState<{
    x: number;
    y: number;
    title: string;
    subtitle: string;
  } | null>(null);

  // Sync live telemetry or Sim Demo entities
  useEffect(() => {
    if (!visible) return;

    if (simDemo) {
      townSimulation.syncEntities(townSimulation.getSimEntities());
      setCounts(townSimulation.getHudCounts());
      return;
    }

    if (!isTauriRuntime()) {
      townSimulation.syncEntities([]);
      setCounts({ working: 0, idle: 0, waiting: 0 });
      return;
    }

    let cancelled = false;
    void agentTownSnapshot()
      .then((entities) => {
        if (cancelled) return;
        townSimulation.syncEntities(entities);
        setCounts(townSimulation.getHudCounts());
      })
      .catch(() => {});

    void agentTownSubscribe((entities) => {
      if (cancelled) return;
      townSimulation.syncEntities(entities);
      setCounts(townSimulation.getHudCounts());
    }).catch(() => {});

    return () => {
      cancelled = true;
    };
  }, [visible, simDemo]);

  // Strict 30 FPS 2D Canvas animation loop — completely halted when `visible === false`
  // OR when the window is minimized/hidden (`document.hidden === true`).
  useEffect(() => {
    if (!visible) return;
    const canvas = canvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext('2d');
    if (!ctx) return;

    let rafId = 0;
    let lastTick = performance.now();
    let hudTimer = 0;

    const frame = (now: number) => {
      if (document.hidden) {
        rafId = 0;
        return;
      }
      rafId = window.requestAnimationFrame(frame);
      const deltaMs = now - lastTick;
      if (deltaMs < FRAME_INTERVAL_MS) return;
      lastTick = now;

      const dtSec = Math.min(deltaMs / 1000, 0.1);
      townSimulation.step(dtSec, simDemo);
      townSimulation.render(ctx, theme, hoveredRef.current);

      hudTimer += dtSec;
      if (hudTimer >= 0.4) {
        hudTimer = 0;
        setCounts(townSimulation.getHudCounts());
      }
    };

    const startLoop = () => {
      if (document.hidden || rafId !== 0) return;
      lastTick = performance.now();
      townSimulation.render(ctx, theme, hoveredRef.current);
      rafId = window.requestAnimationFrame(frame);
    };

    const stopLoop = () => {
      if (rafId !== 0) {
        window.cancelAnimationFrame(rafId);
        rafId = 0;
      }
    };

    const onVisibilityChange = () => {
      if (document.hidden) {
        stopLoop();
      } else {
        startLoop();
      }
    };

    document.addEventListener('visibilitychange', onVisibilityChange);
    startLoop();

    return () => {
      document.removeEventListener('visibilitychange', onVisibilityChange);
      stopLoop();
    };
  }, [visible, theme, simDemo]);

  function clientToWorld(e: React.MouseEvent<HTMLCanvasElement>): { x: number; y: number } | null {
    const canvas = canvasRef.current;
    if (!canvas) return null;
    const rect = canvas.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) return null;
    return {
      x: ((e.clientX - rect.left) / rect.width) * WORLD_W,
      y: ((e.clientY - rect.top) / rect.height) * WORLD_H,
    };
  }

  function handleMouseMove(e: React.MouseEvent<HTMLCanvasElement>) {
    const pt = clientToWorld(e);
    if (!pt) return;
    const hit = townSimulation.hitTest(pt.x, pt.y);
    hoveredRef.current = hit;

    if (!hit) {
      setTooltip(null);
      return;
    }

    const rect = e.currentTarget.getBoundingClientRect();
    const relX = e.clientX - rect.left + 12;
    const relY = e.clientY - rect.top + 12;

    if (hit.kind === 'agent') {
      setTooltip({
        x: relX,
        y: relY,
        title: `${hit.actor.entity.label} (${hit.actor.entity.provider})`,
        subtitle: `${hit.actor.entity.activity} · ${hit.actor.entity.detail}`,
      });
    } else {
      setTooltip({
        x: relX,
        y: relY,
        title: hit.building.title,
        subtitle: `Click to focus ${hit.building.focusTarget} pane`,
      });
    }
  }

  function handleClick(e: React.MouseEvent<HTMLCanvasElement>) {
    const pt = clientToWorld(e);
    if (!pt) return;
    const hit = townSimulation.hitTest(pt.x, pt.y);
    if (!hit) return;
    if (hit.kind === 'agent') {
      onFocusAgent(hit.actor.entity);
    } else {
      onFocusBuilding(hit.building);
    }
  }

  if (!visible) return null;

  return (
    <div
      className="flex min-h-0 flex-1 flex-col overflow-hidden"
      style={{ backgroundColor: 'var(--bg-surface)' }}
    >
      <div
        className="flex flex-wrap items-center justify-between gap-2 px-3 py-1.5 hairline-b"
        style={{ backgroundColor: 'var(--bg-rail)' }}
      >
        <div className="flex items-center gap-3 text-xs font-mono-code">
          <span className="font-semibold uppercase tracking-wide">Agent Activity Town</span>
          <span
            className="px-2 py-0.5 text-[11px] hairline-all"
            style={{ backgroundColor: 'var(--bg-surface)', color: 'var(--ink-primary)' }}
          >
            Active: {counts.working} Working · {counts.idle} Idle · {counts.waiting} Waiting
          </span>
        </div>

        <div className="flex items-center gap-2">
          <span className="text-[11px]" style={{ color: 'var(--ink-muted)' }}>
            Click agent or building to focus · Ctrl+Shift+T
          </span>
          <button
            type="button"
            onClick={() => setSimDemo((v) => !v)}
            className="px-2.5 py-0.5 text-[11px] font-medium hairline-all cursor-pointer"
            style={{
              backgroundColor: simDemo ? 'var(--accent-primary)' : 'var(--bg-surface)',
              color: simDemo ? 'var(--accent-ink)' : 'var(--ink-primary)',
            }}
          >
            {simDemo ? 'Sim Demo: ON (8 Agents)' : 'Sim Demo: OFF (Live)'}
          </button>
        </div>
      </div>

      <div className="relative flex min-h-0 flex-1 items-center justify-center p-3 overflow-hidden">
        <div className="relative max-h-full max-w-full hairline-all">
          <canvas
            ref={canvasRef}
            width={WORLD_W}
            height={WORLD_H}
            onMouseMove={handleMouseMove}
            onMouseLeave={() => {
              hoveredRef.current = null;
              setTooltip(null);
            }}
            onClick={handleClick}
            className="block max-h-[calc(100vh-116px)] max-w-full cursor-pointer"
            style={{
              imageRendering: 'pixelated',
              aspectRatio: `${WORLD_W} / ${WORLD_H}`,
            }}
          />

          {tooltip && (
            <div
              className="pointer-events-none absolute z-10 px-2.5 py-1.5 text-xs hairline-all"
              style={{
                left: Math.min(tooltip.x, 680),
                top: Math.min(tooltip.y, 440),
                backgroundColor: 'var(--bg-elevated)',
                color: 'var(--ink-primary)',
              }}
            >
              <div className="font-mono-code font-semibold text-[11px]">{tooltip.title}</div>
              <div className="text-[11px]" style={{ color: 'var(--ink-secondary)' }}>
                {tooltip.subtitle}
              </div>
            </div>
          )}
        </div>
      </div>
    </div>
  );
});

export default AgentTownView;
