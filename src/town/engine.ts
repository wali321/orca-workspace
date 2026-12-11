import type { AgentTownActivity, AgentTownEntity, AgentTownProvider } from '../ipc/contracts';
import type { ThemeMode } from '../store/workspaceStore';
import {
  BUILDINGS,
  DESPAWN_GATE_TILE,
  FOUNTAIN_CENTER_TILE,
  NOTICE_BOARD_TILE,
  TILE,
  WORLD_H,
  WORLD_W,
  buildWalkableGrid,
  buildingForActivity,
  type BuildingDef,
} from './layout';
import { getTownPalette } from './palette';
import { findGridPath, type GridPoint } from './pathfinding';
import { INK } from './pixelArt';
import {
  buildTownSpriteAtlas,
  rebakeStaticLayer,
  type FacingDir,
  type TownSpriteAtlas,
} from './sprites';

export interface TownAgentActor {
  entity: AgentTownEntity;
  x: number;
  y: number;
  targetTile: GridPoint;
  path: GridPoint[];
  dir: FacingDir;
  animFrame: number;
  animTimer: number;
  despawning: boolean;
}

export type TownHitResult =
  | { kind: 'agent'; actor: TownAgentActor }
  | { kind: 'building'; building: BuildingDef }
  | null;

const IDLE_PLAZA_SPOTS: GridPoint[] = [
  { x: 25, y: 15 },
  { x: 25, y: 18 },
  { x: 27, y: 14 },
  { x: 33, y: 14 },
  { x: 34, y: 18 },
  { x: 27, y: 19 },
  { x: 33, y: 19 },
  { x: 35, y: 16 },
];

const SIM_CYCLE: Array<{ activity: AgentTownActivity; detail: string }> = [
  { activity: 'planning', detail: 'Planning refactor' },
  { activity: 'coding', detail: 'Writing Rust code' },
  { activity: 'git_worktree', detail: 'Locking worktree' },
  { activity: 'terminal', detail: 'ConPTY build' },
  { activity: 'testing', detail: 'cargo test' },
  { activity: 'reviewing', detail: 'Diff annotations' },
  { activity: 'waiting_permission', detail: 'Needs permission' },
  { activity: 'cooldown_429', detail: '429 cooldown' },
  { activity: 'idle', detail: 'Coffee break' },
];

const SIM_SEED: Array<{ id: string; label: string; provider: AgentTownProvider; offset: number }> = [
  { id: 'sim-1', label: 'feat/acp-client', provider: 'agy', offset: 0 },
  { id: 'sim-2', label: 'feat/claude-fix', provider: 'claude', offset: 1 },
  { id: 'sim-3', label: 'fix/cursor-ui', provider: 'cursor', offset: 2 },
  { id: 'sim-4', label: 'shell/main', provider: 'pty', offset: 3 },
  { id: 'sim-5', label: 'test/codex-ci', provider: 'codex', offset: 4 },
  { id: 'sim-6', label: 'review/gemini', provider: 'gemini', offset: 5 },
  { id: 'sim-7', label: 'feat/perm-gate', provider: 'agy', offset: 6 },
  { id: 'sim-8', label: 'chore/commit-msg', provider: 'copilot', offset: 7 },
];

/**
 * Stateful 16-bit 2D Canvas Agent Town simulation:
 * - Single offscreen `atlasCanvas` + dirty-rebuilt `staticLayerCanvas`
 * - Strict integer coordinates (`Math.round`) and `imageSmoothingEnabled = false`
 * - Persists actor positions across hide/show toggles for 0% CPU when hidden.
 */
export class TownSimulation {
  private readonly walkable = buildWalkableGrid();
  private readonly actors = new Map<string, TownAgentActor>();
  private atlas: TownSpriteAtlas | null = null;
  private elapsedSec = 0;
  private simStepTimer = 0;
  private simCycleTick = 0;

  ensureAtlas(theme: ThemeMode): TownSpriteAtlas {
    if (!this.atlas || this.atlas.theme !== theme) {
      this.atlas = buildTownSpriteAtlas(theme);
    }
    return this.atlas;
  }

  getSimEntities(): AgentTownEntity[] {
    return SIM_SEED.map((seed) => {
      const slot = SIM_CYCLE[(seed.offset + this.simCycleTick) % SIM_CYCLE.length]!;
      return {
        id: seed.id,
        worktreeId: seed.id,
        label: seed.label,
        provider: seed.provider,
        activity: slot.activity,
        detail: slot.detail,
      };
    });
  }

  syncEntities(entities: AgentTownEntity[]): void {
    const incomingIds = new Set(entities.map((e) => e.id));

    for (const [id, actor] of this.actors.entries()) {
      if (!incomingIds.has(id) && !actor.despawning) {
        actor.despawning = true;
        actor.entity = { ...actor.entity, activity: 'tombstoned', detail: 'Walking off' };
        this.assignTarget(actor, DESPAWN_GATE_TILE);
      }
    }

    entities.forEach((entity, idx) => {
      const existing = this.actors.get(entity.id);
      const goal = this.computeGoalTile(entity, idx);

      if (!existing) {
        const spawnTile = IDLE_PLAZA_SPOTS[idx % IDLE_PLAZA_SPOTS.length]!;
        const actor: TownAgentActor = {
          entity,
          x: spawnTile.x * TILE + TILE / 2,
          y: spawnTile.y * TILE + TILE / 2,
          targetTile: goal,
          path: findGridPath(this.walkable, spawnTile, goal),
          dir: 'down',
          animFrame: 0,
          animTimer: 0,
          despawning: entity.activity === 'tombstoned',
        };
        this.actors.set(entity.id, actor);
      } else {
        const activityChanged = existing.entity.activity !== entity.activity;
        existing.entity = entity;
        existing.despawning = entity.activity === 'tombstoned';
        if (activityChanged) {
          this.assignTarget(existing, goal);
        }
      }
    });
  }

  step(dtSec: number, simMode: boolean): void {
    this.elapsedSec += dtSec;

    if (simMode) {
      this.simStepTimer += dtSec;
      if (this.simStepTimer >= 4.5) {
        this.simStepTimer = 0;
        this.simCycleTick++;
        this.syncEntities(this.getSimEntities());
      }
    }

    const speedPxPerSec = 68;
    const toRemove: string[] = [];

    for (const [id, actor] of this.actors.entries()) {
      const nextWp = actor.path[0];
      if (nextWp) {
        const tx = nextWp.x * TILE + TILE / 2;
        const ty = nextWp.y * TILE + TILE / 2;
        const dx = tx - actor.x;
        const dy = ty - actor.y;
        const dist = Math.hypot(dx, dy);

        if (Math.abs(dx) >= Math.abs(dy)) {
          actor.dir = dx >= 0 ? 'right' : 'left';
        } else {
          actor.dir = dy >= 0 ? 'down' : 'up';
        }

        const stepDist = speedPxPerSec * dtSec;
        if (dist <= stepDist) {
          actor.x = tx;
          actor.y = ty;
          actor.path.shift();
        } else {
          actor.x += (dx / dist) * stepDist;
          actor.y += (dy / dist) * stepDist;
        }

        actor.animTimer += dtSec;
        if (actor.animTimer >= 0.14) {
          actor.animTimer = 0;
          actor.animFrame = (actor.animFrame + 1) % 4;
        }
      } else {
        actor.dir = 'down';
        actor.animTimer += dtSec;
        if (actor.animTimer >= 0.4) {
          actor.animTimer = 0;
          actor.animFrame = actor.animFrame === 0 ? 1 : 0;
        }
        if (actor.despawning) {
          toRemove.push(id);
        }
      }
    }

    for (const id of toRemove) {
      this.actors.delete(id);
    }
  }

  getHudCounts(): { working: number; idle: number; waiting: number } {
    let working = 0;
    let idle = 0;
    let waiting = 0;
    for (const actor of this.actors.values()) {
      if (actor.despawning) continue;
      const a = actor.entity.activity;
      if (a === 'waiting_permission' || a === 'cooldown_429') {
        waiting++;
      } else if (a === 'idle' || a === 'detached') {
        idle++;
      } else {
        working++;
      }
    }
    return { working, idle, waiting };
  }

  hitTest(worldX: number, worldY: number): TownHitResult {
    const sorted = Array.from(this.actors.values()).sort((a, b) => b.y - a.y);
    for (const actor of sorted) {
      if (
        worldX >= actor.x - 16 &&
        worldX <= actor.x + 16 &&
        worldY >= actor.y - 40 &&
        worldY <= actor.y + 8
      ) {
        return { kind: 'agent', actor };
      }
    }

    for (const b of BUILDINGS) {
      const bx = b.tx * TILE;
      const by = b.ty * TILE;
      const bw = b.tw * TILE;
      const bh = b.th * TILE;
      if (worldX >= bx && worldX <= bx + bw && worldY >= by && worldY <= by + bh + 18) {
        return { kind: 'building', building: b };
      }
    }

    return null;
  }

  render(ctx: CanvasRenderingContext2D, theme: ThemeMode, hovered: TownHitResult): void {
    const atlas = this.ensureAtlas(theme);
    const palette = getTownPalette(theme);
    ctx.imageSmoothingEnabled = false;

    // Group active occupants & build occupied-building bitmask
    const occupantsByBuilding = new Map<string, TownAgentActor[]>();
    let hasPendingPermission = false;
    let activeMask = 0;

    for (const actor of this.actors.values()) {
      if (actor.despawning) continue;
      if (actor.entity.activity === 'waiting_permission') {
        hasPendingPermission = true;
      }
      const b = buildingForActivity(actor.entity.activity);
      const list = occupantsByBuilding.get(b.id) ?? [];
      list.push(actor);
      occupantsByBuilding.set(b.id, list);
    }

    BUILDINGS.forEach((b, idx) => {
      if ((occupantsByBuilding.get(b.id)?.length ?? 0) > 0) {
        activeMask |= 1 << idx;
      }
    });

    // Re-bake static layer ONLY when active-building bitmask flips
    rebakeStaticLayer(atlas, activeMask);

    // 1. Single-blit cached static layer (terrain + props + building shells + nameplates)
    ctx.drawImage(atlas.staticLayerCanvas, 0, 0);

    // 2. Animated 2x Central Coffee Fountain water ripples + rising steam pixels
    const animTick = Math.floor(this.elapsedSec * 2.5) % 2;
    const fRect = atlas.fountainRects[animTick]!;
    const fx = FOUNTAIN_CENTER_TILE.x * TILE;
    const fy = FOUNTAIN_CENTER_TILE.y * TILE;
    ctx.drawImage(
      atlas.atlasCanvas,
      fRect.x,
      fRect.y,
      fRect.w,
      fRect.h,
      Math.round(fx - 32),
      Math.round(fy - 24),
      64,
      48,
    );

    ctx.fillStyle = palette.steam;
    for (let i = 0; i < 4; i++) {
      const phase = (this.elapsedSec * 1.3 + i * 0.25) % 1;
      const sx = Math.round(fx - 6 + i * 4 + Math.sin(this.elapsedSec * 3 + i) * 2);
      const sy = Math.round(fy - 14 - phase * 16);
      ctx.globalAlpha = 1 - phase;
      ctx.fillRect(sx, sy, 2, 2);
    }
    ctx.globalAlpha = 1;

    // 3. Dynamic cutaway workshop animation frame + hover highlight + status pills
    for (const b of BUILDINGS) {
      const bx = b.tx * TILE;
      const by = b.ty * TILE;
      const bw = b.tw * TILE;
      const bh = b.th * TILE;
      const occupants = occupantsByBuilding.get(b.id) ?? [];
      const isActive = occupants.length > 0;
      const isHovered = hovered?.kind === 'building' && hovered.building.id === b.id;

      // Animate cutaway workshop bay on frame 1 for active workshop buildings
      if (isActive && animTick === 1 && b.style !== 'plaza_fountain') {
        const rects = atlas.buildingRects[b.id];
        if (rects) {
          ctx.drawImage(
            atlas.atlasCanvas,
            rects.work1.x,
            rects.work1.y,
            rects.work1.w,
            rects.work1.h,
            bx,
            by,
            bw,
            bh,
          );
          // Redraw wooden signboard over animated frame
          ctx.fillStyle = INK;
          ctx.fillRect(bx + 4, by + bh - 12, bw - 8, 12);
          ctx.fillStyle = palette.signBg;
          ctx.fillRect(bx + 5, by + bh - 11, bw - 10, 10);
          ctx.fillStyle = palette.signText;
          ctx.font = 'bold 8px monospace';
          ctx.textAlign = 'center';
          ctx.textBaseline = 'middle';
          ctx.fillText(b.title, Math.round(bx + bw / 2), by + bh - 6);
        }
      }

      if (isHovered) {
        ctx.strokeStyle = palette.windowLit;
        ctx.lineWidth = 2;
        ctx.strokeRect(bx - 1, by - 1, bw + 2, bh + 2);
      }

      // Compact pixel-bordered Status Pill beneath building
      const pillY = by + bh + 2;
      const primaryOccupant = occupants[0];
      const isWarn =
        primaryOccupant?.entity.activity === 'cooldown_429' ||
        primaryOccupant?.entity.activity === 'waiting_permission';
      const pillText = primaryOccupant
        ? `● WORKING: ${primaryOccupant.entity.detail.slice(0, 14)}`
        : '● IDLE';

      ctx.fillStyle = INK;
      ctx.fillRect(bx + 4, pillY, bw - 8, 13);
      ctx.fillStyle = isWarn
        ? palette.pillWarnBg
        : isActive
          ? palette.pillWorkBg
          : palette.pillIdleBg;
      ctx.fillRect(bx + 5, pillY + 1, bw - 10, 11);
      ctx.fillStyle = isWarn
        ? palette.pillWarnText
        : isActive
          ? palette.pillWorkText
          : palette.pillIdleText;
      ctx.font = 'bold 8px monospace';
      ctx.textAlign = 'center';
      ctx.textBaseline = 'middle';
      ctx.fillText(pillText, Math.round(bx + bw / 2), pillY + 7);
    }

    // 4. Pulsing `NEW!` badge on Notice / Permissions Board when permission is pending
    if (hasPendingPermission) {
      const nx = NOTICE_BOARD_TILE.x * TILE;
      const ny = NOTICE_BOARD_TILE.y * TILE;
      const bounce = Math.floor(this.elapsedSec * 3) % 2 === 0 ? 0 : -2;
      ctx.fillStyle = INK;
      ctx.fillRect(nx - 14, ny - 28 + bounce, 28, 12);
      ctx.fillStyle = '#C9382E';
      ctx.fillRect(nx - 13, ny - 27 + bounce, 26, 10);
      ctx.fillStyle = '#FAF7F0';
      ctx.font = 'bold 8px monospace';
      ctx.textAlign = 'center';
      ctx.textBaseline = 'middle';
      ctx.fillText('NEW!', nx, ny - 22 + bounce);
    }

    // 5. Render Y-sorted 16x24 pixel characters at crisp 2x integer scale (32x48) from single atlas
    const sortedActors = Array.from(this.actors.values()).sort((a, b) => a.y - b.y);
    for (const actor of sortedActors) {
      const isMoving = actor.path.length > 0;
      const spriteRect = isMoving
        ? atlas.characterWalkRects[actor.entity.provider][actor.dir][actor.animFrame % 4]!
        : actor.entity.activity === 'idle'
          ? atlas.characterCoffeeRects[actor.entity.provider][actor.animFrame % 2]!
          : atlas.characterWorkRects[actor.entity.provider][actor.animFrame % 2]!;

      const drawX = Math.round(actor.x - 16);
      const drawY = Math.round(actor.y - 40);

      if (hovered?.kind === 'agent' && hovered.actor.entity.id === actor.entity.id) {
        ctx.fillStyle = palette.windowLit;
        ctx.fillRect(drawX + 4, drawY + 40, 24, 5);
      }

      ctx.drawImage(
        atlas.atlasCanvas,
        spriteRect.x,
        spriteRect.y,
        spriteRect.w,
        spriteRect.h,
        drawX,
        drawY,
        32,
        48,
      );

      // Crisp nameplate pill
      const tag = actor.entity.label.slice(0, 12);
      const tagW = Math.max(38, tag.length * 5 + 8);
      ctx.fillStyle = INK;
      ctx.fillRect(Math.round(actor.x - tagW / 2), drawY + 46, tagW, 10);
      ctx.fillStyle = palette.signText;
      ctx.font = 'bold 8px monospace';
      ctx.textAlign = 'center';
      ctx.textBaseline = 'middle';
      ctx.fillText(tag, Math.round(actor.x), drawY + 51);

      // Floating pixel speech bubble when stationary
      if (!isMoving) {
        const bubble = speechSymbol(actor.entity.activity, this.elapsedSec);
        if (bubble) {
          const bx = Math.round(actor.x - 12);
          const by = drawY - 12;
          const isAlert =
            actor.entity.activity === 'waiting_permission' ||
            actor.entity.activity === 'cooldown_429';
          ctx.fillStyle = INK;
          ctx.fillRect(bx, by, 24, 12);
          ctx.fillStyle = isAlert ? '#C9382E' : '#FAF7F0';
          ctx.fillRect(bx + 1, by + 1, 22, 10);
          ctx.fillStyle = isAlert ? '#FAF7F0' : INK;
          ctx.font = 'bold 8px monospace';
          ctx.fillText(bubble, Math.round(actor.x), by + 6);
        }
      }
    }
  }

  private assignTarget(actor: TownAgentActor, goal: GridPoint): void {
    const curTile = {
      x: Math.round((actor.x - TILE / 2) / TILE),
      y: Math.round((actor.y - TILE / 2) / TILE),
    };
    actor.targetTile = goal;
    actor.path = findGridPath(this.walkable, curTile, goal);
  }

  private computeGoalTile(entity: AgentTownEntity, idx: number): GridPoint {
    if (entity.activity === 'tombstoned') {
      return DESPAWN_GATE_TILE;
    }
    if (entity.activity === 'waiting_permission') {
      return { x: NOTICE_BOARD_TILE.x - 1, y: NOTICE_BOARD_TILE.y + 1 };
    }
    if (entity.activity === 'idle') {
      return IDLE_PLAZA_SPOTS[idx % IDLE_PLAZA_SPOTS.length]!;
    }
    const b = buildingForActivity(entity.activity);
    const offset = (idx % 3) - 1;
    return { x: b.doorTile.x + offset, y: b.doorTile.y };
  }
}

function speechSymbol(activity: AgentTownActivity, elapsedSec: number): string | null {
  switch (activity) {
    case 'waiting_permission':
      return '!';
    case 'cooldown_429':
      return '429';
    case 'planning':
      return '?';
    case 'coding':
    case 'terminal':
    case 'git_worktree':
      return Math.floor(elapsedSec * 2) % 2 === 0 ? '...' : '..';
    case 'testing':
    case 'reviewing':
      return '✓';
    case 'idle':
      return Math.floor(elapsedSec) % 2 === 0 ? 'zZz' : '☕';
    default:
      return null;
  }
}

export const townSimulation = new TownSimulation();
export { WORLD_W, WORLD_H };
