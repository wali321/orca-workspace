import type { AgentTownActivity } from '../ipc/contracts';

export const TILE = 16;
export const GRID_COLS = 60;
export const GRID_ROWS = 35;
export const WORLD_W = GRID_COLS * TILE; // 960
export const WORLD_H = GRID_ROWS * TILE; // 560

export type BuildingId =
  | 'agy_planner'
  | 'copilot_codegen'
  | 'git_worktree'
  | 'conpty_lab'
  | 'test_arena'
  | 'diff_review'
  | 'coffee_plaza'
  | 'quota_breaker'
  | 'sqlite_store'
  | 'file_watcher'
  | 'tombstone_yard';

export type BuildingStyle =
  | 'purple_roof'
  | 'blue_roof'
  | 'amber_crates'
  | 'teal_lab'
  | 'red_awning'
  | 'green_roof'
  | 'plaza_fountain'
  | 'red_blue_breaker'
  | 'stone_columns'
  | 'teal_eye'
  | 'slate_yard';

export interface BuildingDef {
  id: BuildingId;
  title: string;
  shortTag: string;
  style: BuildingStyle;
  /** Tile coordinates (x, y, width, height) */
  tx: number;
  ty: number;
  tw: number;
  th: number;
  /** Walkable entrance tile directly on the road in front of the building */
  doorTile: { x: number; y: number };
  /** Target workspace pane when clicked */
  focusTarget: 'chat' | 'terminal' | 'diff' | 'sidebar';
  activities: AgentTownActivity[];
}

export const BUILDINGS: BuildingDef[] = [
  // Top Row (y = 2..7, road along y = 9)
  {
    id: 'agy_planner',
    title: 'Agy Planner Hub',
    shortTag: 'AGY',
    style: 'purple_roof',
    tx: 3,
    ty: 2,
    tw: 9,
    th: 6,
    doorTile: { x: 7, y: 9 },
    focusTarget: 'chat',
    activities: ['planning'],
  },
  {
    id: 'copilot_codegen',
    title: 'Copilot Codegen',
    shortTag: 'COP',
    style: 'blue_roof',
    tx: 14,
    ty: 2,
    tw: 9,
    th: 6,
    doorTile: { x: 18, y: 9 },
    focusTarget: 'chat',
    activities: ['coding'],
  },
  {
    id: 'git_worktree',
    title: 'Git Worktree Yard',
    shortTag: 'GIT',
    style: 'amber_crates',
    tx: 25,
    ty: 2,
    tw: 10,
    th: 6,
    doorTile: { x: 30, y: 9 },
    focusTarget: 'sidebar',
    activities: ['git_worktree'],
  },
  {
    id: 'conpty_lab',
    title: 'ConPTY Terminal Lab',
    shortTag: 'PTY',
    style: 'teal_lab',
    tx: 37,
    ty: 2,
    tw: 9,
    th: 6,
    doorTile: { x: 41, y: 9 },
    focusTarget: 'terminal',
    activities: ['terminal'],
  },
  {
    id: 'test_arena',
    title: 'Test Runner Arena',
    shortTag: 'TST',
    style: 'red_awning',
    tx: 48,
    ty: 2,
    tw: 9,
    th: 6,
    doorTile: { x: 52, y: 9 },
    focusTarget: 'terminal',
    activities: ['testing'],
  },

  // Middle Row (y = 13..19, roads along y = 9, y = 22, x = 16, x = 43)
  {
    id: 'diff_review',
    title: 'Diff Review Station',
    shortTag: 'DIF',
    style: 'green_roof',
    tx: 3,
    ty: 13,
    tw: 10,
    th: 6,
    doorTile: { x: 8, y: 21 },
    focusTarget: 'diff',
    activities: ['reviewing'],
  },
  {
    id: 'coffee_plaza',
    title: 'Coffee Fountain & Plaza',
    shortTag: 'PLZ',
    style: 'plaza_fountain',
    tx: 21,
    ty: 12,
    tw: 18,
    th: 8,
    doorTile: { x: 30, y: 21 },
    focusTarget: 'chat',
    activities: ['idle', 'waiting_permission'],
  },
  {
    id: 'quota_breaker',
    title: 'Quota Circuit Breaker',
    shortTag: '429',
    style: 'red_blue_breaker',
    tx: 47,
    ty: 13,
    tw: 10,
    th: 6,
    doorTile: { x: 52, y: 21 },
    focusTarget: 'chat',
    activities: ['cooldown_429'],
  },

  // Bottom Row (y = 25..30, road along y = 22)
  {
    id: 'sqlite_store',
    title: 'SQLite WAL Store',
    shortTag: 'WAL',
    style: 'stone_columns',
    tx: 6,
    ty: 25,
    tw: 12,
    th: 6,
    doorTile: { x: 12, y: 23 },
    focusTarget: 'sidebar',
    activities: [],
  },
  {
    id: 'file_watcher',
    title: 'File Watcher',
    shortTag: 'FSW',
    style: 'teal_eye',
    tx: 24,
    ty: 25,
    tw: 12,
    th: 6,
    doorTile: { x: 30, y: 23 },
    focusTarget: 'diff',
    activities: [],
  },
  {
    id: 'tombstone_yard',
    title: 'Detached / Tombstone Yard',
    shortTag: 'END',
    style: 'slate_yard',
    tx: 42,
    ty: 25,
    tw: 13,
    th: 6,
    doorTile: { x: 48, y: 23 },
    focusTarget: 'sidebar',
    activities: ['detached', 'tombstoned'],
  },
];

/** Notice / Permissions board inside the Central Plaza */
export const NOTICE_BOARD_TILE = { x: 36, y: 15 };
/** Fountain center inside the Central Plaza */
export const FOUNTAIN_CENTER_TILE = { x: 30, y: 16 };
/** Despawn gate at the right perimeter for tombstoned agents walking off */
export const DESPAWN_GATE_TILE = { x: 58, y: 22 };

export function buildingForActivity(activity: AgentTownActivity): BuildingDef {
  const found = BUILDINGS.find((b) => b.activities.includes(activity));
  return found ?? BUILDINGS.find((b) => b.id === 'coffee_plaza')!;
}

/**
 * Computes the walkable cobblestone road mask (60x35).
 * Agents strictly walk on paved paths and plaza stones, never clipping through walls.
 */
export function buildWalkableGrid(): Uint8Array {
  const grid = new Uint8Array(GRID_COLS * GRID_ROWS);
  const markRect = (x0: number, y0: number, x1: number, y1: number) => {
    for (let y = Math.max(1, y0); y <= Math.min(GRID_ROWS - 2, y1); y++) {
      for (let x = Math.max(1, x0); x <= Math.min(GRID_COLS - 2, x1); x++) {
        grid[y * GRID_COLS + x] = 1;
      }
    }
  };

  // Main horizontal avenues
  markRect(3, 9, 56, 10);
  markRect(3, 21, 58, 23);

  // Vertical connecting avenues
  markRect(16, 9, 18, 23);
  markRect(42, 9, 44, 23);
  markRect(29, 9, 31, 23);

  // Central Plaza walkable courtyard (around the fountain)
  markRect(22, 13, 38, 20);
  // Carve out the fountain basin itself so agents walk around it
  for (let y = 15; y <= 17; y++) {
    for (let x = 28; x <= 31; x++) {
      grid[y * GRID_COLS + x] = 0;
    }
  }

  // Ensure every building doorTile is walkable
  for (const b of BUILDINGS) {
    grid[b.doorTile.y * GRID_COLS + b.doorTile.x] = 1;
  }

  return grid;
}
