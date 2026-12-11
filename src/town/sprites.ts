import type { AgentTownProvider } from '../ipc/contracts';
import type { ThemeMode } from '../store/workspaceStore';
import {
  BUILDINGS,
  FOUNTAIN_CENTER_TILE,
  GRID_COLS,
  GRID_ROWS,
  NOTICE_BOARD_TILE,
  TILE,
  WORLD_H,
  WORLD_W,
  buildWalkableGrid,
  type BuildingDef,
} from './layout';
import { getTownPalette, type TownPalette } from './palette';
import {
  BENCH_MATRIX_16,
  INK,
  LAMP_MATRIX_16,
  NOTICE_BOARD_MATRIX_16,
  TREE_MATRIX_16,
  blitMatrix,
  drawFountainBase,
  drawPixelBuilding,
  drawPixelCharacter,
  type FacingDir,
} from './pixelArt';

export type { FacingDir };

export interface AtlasRect {
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface TownSpriteAtlas {
  theme: ThemeMode;
  /** Single offscreen sprite-sheet canvas holding ALL buildings, fountain frames, and characters. */
  atlasCanvas: HTMLCanvasElement;
  /** Cached static terrain + props + building shells (re-baked only when active building bitmask changes). */
  staticLayerCanvas: HTMLCanvasElement;
  /** Pure terrain + props layer without buildings so dirty building re-bakes are instant. */
  terrainBaseCanvas: HTMLCanvasElement;
  /** Optional custom PNG overrides loaded from public/town/buildings.png & characters.png */
  customBuildingsImg: HTMLImageElement | null;
  customCharactersImg: HTMLImageElement | null;
  lastActiveMask: number;
  buildingRects: Record<string, { idle: AtlasRect; work0: AtlasRect; work1: AtlasRect }>;
  fountainRects: [AtlasRect, AtlasRect];
  characterWalkRects: Record<AgentTownProvider, Record<FacingDir, AtlasRect[]>>;
  characterWorkRects: Record<AgentTownProvider, [AtlasRect, AtlasRect]>;
  characterCoffeeRects: Record<AgentTownProvider, [AtlasRect, AtlasRect]>;
}

const BLD_W = 64;
const BLD_H = 56;
const CHAR_W = 16;
const CHAR_H = 24;

function makeCanvas(w: number, h: number): [HTMLCanvasElement, CanvasRenderingContext2D] {
  const c = document.createElement('canvas');
  c.width = w;
  c.height = h;
  const ctx = c.getContext('2d')!;
  ctx.imageSmoothingEnabled = false;
  return [c, ctx];
}

/**
 * Bakes all 16-bit indexed pixel-art sprites into a SINGLE offscreen `atlasCanvas`
 * and pre-renders the static terrain + props into `terrainBaseCanvas`.
 */
export function buildTownSpriteAtlas(theme: ThemeMode): TownSpriteAtlas {
  const palette = getTownPalette(theme);
  const walkable = buildWalkableGrid();

  // Single atlas dimensions: 10 building rows x 3 states (192x560) + right columns for fountain & all 7 character providers
  const [atlasCanvas, aCtx] = makeCanvas(512, 1024);

  const buildingRects: TownSpriteAtlas['buildingRects'] = {};
  let rowY = 0;
  for (const b of BUILDINGS) {
    if (b.style === 'plaza_fountain') continue;
    const idleRect: AtlasRect = { x: 0, y: rowY, w: BLD_W, h: BLD_H };
    const work0Rect: AtlasRect = { x: BLD_W, y: rowY, w: BLD_W, h: BLD_H };
    const work1Rect: AtlasRect = { x: BLD_W * 2, y: rowY, w: BLD_W, h: BLD_H };

    drawPixelBuilding(aCtx, b.style, palette, idleRect.x, idleRect.y, false, 0);
    drawPixelBuilding(aCtx, b.style, palette, work0Rect.x, work0Rect.y, true, 0);
    drawPixelBuilding(aCtx, b.style, palette, work1Rect.x, work1Rect.y, true, 1);

    buildingRects[b.id] = { idle: idleRect, work0: work0Rect, work1: work1Rect };
    rowY += BLD_H;
  }

  // Pack 2 animated fountain water-ripple frames (32x24 each)
  const fountain0: AtlasRect = { x: 200, y: 0, w: 32, h: 24 };
  const fountain1: AtlasRect = { x: 236, y: 0, w: 32, h: 24 };
  drawFountainBase(aCtx, fountain0.x, fountain0.y, palette, 0);
  drawFountainBase(aCtx, fountain1.x, fountain1.y, palette, 1);

  // Pack all 16x24 character sprites (7 providers x 4 dirs x 4 walk frames + 2 work + 2 coffee)
  const providers: AgentTownProvider[] = [
    'agy',
    'copilot',
    'claude',
    'cursor',
    'codex',
    'gemini',
    'pty',
  ];
  const dirs: FacingDir[] = ['down', 'up', 'left', 'right'];
  const characterWalkRects = {} as TownSpriteAtlas['characterWalkRects'];
  const characterWorkRects = {} as TownSpriteAtlas['characterWorkRects'];
  const characterCoffeeRects = {} as TownSpriteAtlas['characterCoffeeRects'];

  let charY = 32;
  for (const p of providers) {
    characterWalkRects[p] = {} as Record<FacingDir, AtlasRect[]>;
    for (const d of dirs) {
      const frames: AtlasRect[] = [];
      for (let f = 0; f < 4; f++) {
        const rect: AtlasRect = { x: 200 + f * CHAR_W, y: charY, w: CHAR_W, h: CHAR_H };
        drawPixelCharacter(aCtx, p, d, f, 'walk', rect.x, rect.y);
        frames.push(rect);
      }
      characterWalkRects[p][d] = frames;
      charY += CHAR_H;
    }
    const w0: AtlasRect = { x: 200, y: charY, w: CHAR_W, h: CHAR_H };
    const w1: AtlasRect = { x: 200 + CHAR_W, y: charY, w: CHAR_W, h: CHAR_H };
    const c0: AtlasRect = { x: 200 + CHAR_W * 2, y: charY, w: CHAR_W, h: CHAR_H };
    const c1: AtlasRect = { x: 200 + CHAR_W * 3, y: charY, w: CHAR_W, h: CHAR_H };
    drawPixelCharacter(aCtx, p, 'down', 0, 'work', w0.x, w0.y);
    drawPixelCharacter(aCtx, p, 'down', 1, 'work', w1.x, w1.y);
    drawPixelCharacter(aCtx, p, 'down', 0, 'coffee', c0.x, c0.y);
    drawPixelCharacter(aCtx, p, 'down', 1, 'coffee', c1.x, c1.y);
    characterWorkRects[p] = [w0, w1];
    characterCoffeeRects[p] = [c0, c1];
    charY += CHAR_H + 4;
  }

  const terrainBaseCanvas = renderTerrainBase(palette, walkable);
  const [staticLayerCanvas] = makeCanvas(WORLD_W, WORLD_H);

  const atlas: TownSpriteAtlas = {
    theme,
    atlasCanvas,
    staticLayerCanvas,
    terrainBaseCanvas,
    customBuildingsImg: null,
    customCharactersImg: null,
    lastActiveMask: -1,
    buildingRects,
    fountainRects: [fountain0, fountain1],
    characterWalkRects,
    characterWorkRects,
    characterCoffeeRects,
  };

  // Optional custom PNG overrides from public/town/*.png (gracefully ignored if absent)
  tryLoadOptionalPng('/town/buildings.png', (img) => {
    atlas.customBuildingsImg = img;
    atlas.lastActiveMask = -1;
  });
  tryLoadOptionalPng('/town/characters.png', (img) => {
    atlas.customCharactersImg = img;
  });

  rebakeStaticLayer(atlas, 0);
  return atlas;
}

/**
 * Re-bakes `staticLayerCanvas` ONLY when the occupied-building bitmask changes.
 * Steady frames do zero rebaking — just a single `drawImage(staticLayerCanvas, 0, 0)`.
 */
export function rebakeStaticLayer(atlas: TownSpriteAtlas, activeMask: number): void {
  if (atlas.lastActiveMask === activeMask) return;
  atlas.lastActiveMask = activeMask;

  const palette = getTownPalette(atlas.theme);
  const ctx = atlas.staticLayerCanvas.getContext('2d')!;
  ctx.imageSmoothingEnabled = false;

  ctx.drawImage(atlas.terrainBaseCanvas, 0, 0);

  BUILDINGS.forEach((b: BuildingDef, idx: number) => {
    const bx = b.tx * TILE;
    const by = b.ty * TILE;
    const bw = b.tw * TILE;
    const bh = b.th * TILE;
    const isActive = (activeMask & (1 << idx)) !== 0;

    if (b.style !== 'plaza_fountain') {
      const rects = atlas.buildingRects[b.id];
      if (rects) {
        const src = isActive ? rects.work0 : rects.idle;
        ctx.drawImage(atlas.atlasCanvas, src.x, src.y, src.w, src.h, bx, by, bw, bh);
      }
    }

    // Wooden pixel-framed signboard nameplate
    const plateX = bx + 4;
    const plateY = by + bh - 12;
    const plateW = bw - 8;
    ctx.fillStyle = INK;
    ctx.fillRect(plateX, plateY, plateW, 12);
    ctx.fillStyle = palette.signBg;
    ctx.fillRect(plateX + 1, plateY + 1, plateW - 2, 10);
    ctx.fillStyle = palette.signText;
    ctx.font = 'bold 8px monospace';
    ctx.textAlign = 'center';
    ctx.textBaseline = 'middle';
    ctx.fillText(b.title, Math.round(bx + bw / 2), plateY + 6);
  });
}

function renderTerrainBase(p: TownPalette, walkable: Uint8Array): HTMLCanvasElement {
  const [canvas, ctx] = makeCanvas(WORLD_W, WORLD_H);

  // 1. Multi-shade grass tufts + 3-pixel wildflowers
  ctx.fillStyle = p.grassBase;
  ctx.fillRect(0, 0, WORLD_W, WORLD_H);

  for (let y = 0; y < GRID_ROWS; y++) {
    for (let x = 0; x < GRID_COLS; x++) {
      const hash = Math.abs((x * 73856093) ^ (y * 19349663));
      const px = x * TILE;
      const py = y * TILE;

      if ((hash & 3) === 0) {
        ctx.fillStyle = p.grassLight;
        ctx.fillRect(px + 2, py + 4, 2, 2);
        ctx.fillRect(px + 4, py + 2, 2, 4);
        ctx.fillRect(px + 6, py + 4, 2, 2);
      } else if ((hash & 7) === 5) {
        ctx.fillStyle = p.grassShade;
        ctx.fillRect(px + 8, py + 10, 4, 2);
        ctx.fillRect(px + 10, py + 8, 2, 2);
      }

      // 3-pixel wildflowers on open grass
      if (walkable[y * GRID_COLS + x] === 0 && y > 1 && y < GRID_ROWS - 2 && x > 1 && x < GRID_COLS - 2) {
        if (hash % 23 === 0) {
          ctx.fillStyle = p.grassShade;
          ctx.fillRect(px + 7, py + 9, 2, 3);
          ctx.fillStyle =
            hash % 3 === 0 ? p.flowerA : hash % 3 === 1 ? p.flowerB : p.flowerC;
          ctx.fillRect(px + 6, py + 6, 4, 2);
          ctx.fillRect(px + 7, py + 5, 2, 4);
        }
      }
    }
  }

  // 2. Autotiled cobblestone paths with crisp curb edges
  for (let y = 0; y < GRID_ROWS; y++) {
    for (let x = 0; x < GRID_COLS; x++) {
      if (walkable[y * GRID_COLS + x] === 0) continue;
      const px = x * TILE;
      const py = y * TILE;
      const isPlaza = x >= 21 && x <= 39 && y >= 12 && y <= 20;

      ctx.fillStyle = isPlaza ? p.plazaStone : p.roadBase;
      ctx.fillRect(px, py, TILE, TILE);

      // Cobble stone blocks with top-left highlight & bottom-right mortar
      ctx.fillStyle = p.roadEdge;
      ctx.fillRect(px, py + 7, TILE, 1);
      ctx.fillRect(px + 7, py, 1, 8);
      ctx.fillRect(px + 14, py + 8, 1, 8);
      ctx.fillStyle = p.roadTile;
      ctx.fillRect(px + 1, py + 1, 5, 5);
      ctx.fillRect(px + 9, py + 1, 5, 5);
      ctx.fillRect(px + 2, py + 9, 10, 5);

      // Autotile curb edges where road borders grass
      const topGrass = y > 0 && walkable[(y - 1) * GRID_COLS + x] === 0;
      const botGrass = y < GRID_ROWS - 1 && walkable[(y + 1) * GRID_COLS + x] === 0;
      const leftGrass = x > 0 && walkable[y * GRID_COLS + (x - 1)] === 0;
      const rightGrass = x < GRID_COLS - 1 && walkable[y * GRID_COLS + (x + 1)] === 0;

      ctx.fillStyle = INK;
      if (topGrass) ctx.fillRect(px, py, TILE, 2);
      if (botGrass) ctx.fillRect(px, py + TILE - 2, TILE, 2);
      if (leftGrass) ctx.fillRect(px, py, 2, TILE);
      if (rightGrass) ctx.fillRect(px + TILE - 2, py, 2, TILE);
    }
  }

  // 3. Layered pixel hedges around perimeter
  for (let x = 0; x < GRID_COLS; x++) {
    drawHedgeBlock(ctx, x * TILE, 0, p);
    drawHedgeBlock(ctx, x * TILE, (GRID_ROWS - 1) * TILE, p);
  }
  for (let y = 1; y < GRID_ROWS - 1; y++) {
    drawHedgeBlock(ctx, 0, y * TILE, p);
    if (y < 21 || y > 23) {
      drawHedgeBlock(ctx, (GRID_COLS - 1) * TILE, y * TILE, p);
    }
  }

  // 4. 16x16 Layered Canopy Trees (rendered at 2x = 32x32)
  const [tree16, tCtx] = makeCanvas(16, 16);
  blitMatrix(
    tCtx,
    TREE_MATRIX_16,
    {
      O: INK,
      L: p.hedgeLight,
      M: p.hedgeMid,
      D: p.hedgeDark,
      T: '#7D5434',
      B: '#52341E',
      S: 'rgba(15,13,22,0.28)',
    },
    0,
    0,
  );
  const treePositions = [
    [1, 10],
    [1, 19],
    [57, 10],
    [21, 12],
    [38, 12],
    [21, 18],
    [38, 18],
    [2, 31],
    [56, 31],
  ];
  for (const [tx, ty] of treePositions) {
    ctx.drawImage(tree16, 0, 0, 16, 16, tx! * TILE - 4, ty! * TILE - 8, 32, 32);
  }

  // 5. Wooden Park Benches (16x16 -> 2x = 32x32)
  const [bench16, bCtx] = makeCanvas(16, 16);
  blitMatrix(
    bCtx,
    BENCH_MATRIX_16,
    {
      O: INK,
      L: '#C48E54',
      M: '#9E6C3B',
      D: '#704B27',
      S: 'rgba(15,13,22,0.28)',
    },
    0,
    0,
  );
  ctx.drawImage(bench16, 0, 0, 16, 16, 23 * TILE, 14 * TILE, 32, 32);
  ctx.drawImage(bench16, 0, 0, 16, 16, 23 * TILE, 17 * TILE, 32, 32);

  // 6. Victorian Street Lamps with warm radial glow halos (16x16 -> 2x = 32x32)
  const [lamp16, lCtx] = makeCanvas(16, 16);
  blitMatrix(
    lCtx,
    LAMP_MATRIX_16,
    {
      O: INK,
      L: '#525963',
      M: '#363B42',
      G: p.windowLit,
      W: p.windowLitGlow,
      S: 'rgba(15,13,22,0.28)',
    },
    0,
    0,
  );
  for (const [lx, ly] of [
    [19, 9],
    [41, 9],
    [19, 20],
    [41, 20],
  ]) {
    const cx = lx! * TILE + 8;
    const cy = ly! * TILE + 4;
    ctx.fillStyle = p.lampGlow;
    ctx.fillRect(cx - 14, cy - 14, 28, 28);
    ctx.drawImage(lamp16, 0, 0, 16, 16, lx! * TILE - 8, ly! * TILE - 12, 32, 32);
  }

  // 7. Wooden Notices / Permissions Bulletin Board (16x16 -> 2x = 32x32)
  const [board16, nCtx] = makeCanvas(16, 16);
  blitMatrix(
    nCtx,
    NOTICE_BOARD_MATRIX_16,
    {
      O: INK,
      L: '#B57F4A',
      D: '#754C28',
      C: '#DFC9A0',
      W: '#FAF7F0',
      Y: '#F7D266',
      B: '#86B8E8',
      R: '#E06960',
      '0': INK,
      S: 'rgba(15,13,22,0.28)',
    },
    0,
    0,
  );
  ctx.drawImage(
    board16,
    0,
    0,
    16,
    16,
    NOTICE_BOARD_TILE.x * TILE - 16,
    NOTICE_BOARD_TILE.y * TILE - 16,
    32,
    32,
  );

  // Keep reference to fountain center so static terrain has crisp paving under it
  const fx = FOUNTAIN_CENTER_TILE.x * TILE;
  const fy = FOUNTAIN_CENTER_TILE.y * TILE;
  ctx.fillStyle = p.plazaBorder;
  ctx.fillRect(fx - 34, fy - 24, 68, 48);
  ctx.fillStyle = p.plazaStone;
  ctx.fillRect(fx - 32, fy - 22, 64, 44);

  return canvas;
}

function drawHedgeBlock(ctx: CanvasRenderingContext2D, x: number, y: number, p: TownPalette) {
  ctx.fillStyle = INK;
  ctx.fillRect(x, y, TILE, TILE);
  ctx.fillStyle = p.hedgeDark;
  ctx.fillRect(x + 1, y + 1, TILE - 2, TILE - 2);
  ctx.fillStyle = p.hedgeMid;
  ctx.fillRect(x + 2, y + 2, TILE - 4, TILE - 5);
  ctx.fillStyle = p.hedgeLight;
  ctx.fillRect(x + 3, y + 2, 5, 4);
  ctx.fillRect(x + 9, y + 4, 4, 3);
}

function tryLoadOptionalPng(url: string, onLoad: (img: HTMLImageElement) => void): void {
  if (typeof Image === 'undefined') return;
  const img = new Image();
  img.onload = () => onLoad(img);
  img.onerror = () => {
    // Optional override absent — procedural pixel-art atlas remains active.
  };
  img.src = url;
}
