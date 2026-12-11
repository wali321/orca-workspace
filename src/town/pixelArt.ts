import type { AgentTownProvider } from '../ipc/contracts';
import type { BuildingStyle } from './layout';
import type { TownPalette } from './palette';

export const INK = '#1D1A26';

export type FacingDir = 'down' | 'up' | 'left' | 'right';

export interface ColorRamp {
  dark: string;
  mid: string;
  light: string;
  accent?: string;
}

/**
 * Blits an ASCII indexed pixel-art matrix onto a 2D canvas at integer `(ox, oy)`.
 * '.' and ' ' are transparent.
 */
export function blitMatrix(
  ctx: CanvasRenderingContext2D,
  matrix: readonly string[],
  palette: Record<string, string>,
  ox: number,
  oy: number,
): void {
  for (let y = 0; y < matrix.length; y++) {
    const row = matrix[y]!;
    for (let x = 0; x < row.length; x++) {
      const ch = row[x]!;
      if (ch === '.' || ch === ' ') continue;
      const color = palette[ch];
      if (!color) continue;
      ctx.fillStyle = color;
      ctx.fillRect(ox + x, oy + y, 1, 1);
    }
  }
}

// ============================================================================
// 1. 16x16 TERRAIN, TREES, LAMPS, BENCHES, NOTICE BOARD & COFFEE FOUNTAIN
// ============================================================================

export const TREE_MATRIX_16: readonly string[] = [
  '.....OOOOOO.....',
  '...OOLLLLLLOO...',
  '..OLLLLMMLLLLOO.',
  '.OLLLMMMMMMLLLO.',
  '.OLLMMMMMMMMMLO.',
  'OLLMMLMMMMMMMLMO',
  'OLLMDDMMMMMMDDMO',
  'OMDDDDMMDDDDDDMO',
  '.ODDDDDDDDDDDDO.',
  '..OODDDDDDDDOO..',
  '....OOOTTOOO....',
  '.....OOTTOO.....',
  '.....OOTBOO.....',
  '....OOTTBBOO....',
  '...SSOOOOOOSS...',
  '....SSSSSSSS....',
];

export const LAMP_MATRIX_16: readonly string[] = [
  '......OOOO......',
  '.....OLLLLOO....',
  '....OLGGGGGO....',
  '....OLGGWWGO....',
  '.....OLLLLOO....',
  '......OOOO......',
  '.......OO.......',
  '.......OO.......',
  '.......OO.......',
  '.......OO.......',
  '.......OO.......',
  '......OOOO......',
  '.....OOMMOO.....',
  '.....OOOOOO.....',
  '....SSSSSSSS....',
  '................',
];

export const BENCH_MATRIX_16: readonly string[] = [
  '................',
  '................',
  '................',
  '.OOOOOOOOOOOOOO.',
  '.OLLLLLLLLLLLLOO',
  '.OMMMMMMMMMMMMOO',
  '.OOOOOOOOOOOOOO.',
  '.OLLLLLLLLLLLLOO',
  '.ODDDDDDDDDDDDOO',
  '.OOOOOOOOOOOOOO.',
  '..OO........OO..',
  '..OO........OO..',
  '.SSSS......SSSS.',
  '................',
  '................',
  '................',
];

export const NOTICE_BOARD_MATRIX_16: readonly string[] = [
  '.OOOOOOOOOOOOOO.',
  'OLLLLLLLLLLLLLLO',
  'OLCCCCCCCCCCCCDO',
  'OLCWWWCYYYCBBCD0',
  'OLCWWWCYYYCBBCD0',
  'OLCWWWCYYYCBBCD0',
  'OLCCCCCCCCCCCCDO',
  'OLCRRRCCWWWWCCDO',
  'OLCRRRCCWWWWCCDO',
  'OLCCCCCCCCCCCCDO',
  'ODDDDDDDDDDDDDDO',
  '.OOOOOOOOOOOOOO.',
  '...OOD....OOD...',
  '...OOD....OOD...',
  '..SSSS....SSSS..',
  '................',
];

/** 32x24 Tiered Stone Central Coffee Fountain (frame 0 / 1 water ripple) */
export function drawFountainBase(
  ctx: CanvasRenderingContext2D,
  ox: number,
  oy: number,
  p: TownPalette,
  frame: number,
): void {
  // Drop shadow
  ctx.fillStyle = 'rgba(15, 13, 22, 0.34)';
  ctx.fillRect(ox + 2, oy + 20, 28, 4);

  // Outer stone octagonal rim
  const rim = [
    '....OOOOOOOOOOOOOOOOOOOOOOOO....',
    '..OOLLLLLLLLLLLLLLLLLLLLLLLLOO..',
    '.OLLMMMMMMMMMMMMMMMMMMMMMMMMDDO.',
    'OLMMOOOOOOOOOOOOOOOOOOOOOOOOMDDO',
    'OLMOWWWWWWWWWWWWWWWWWWWWWWWWOMDO',
    'OLMOWBBBBBBBBBBBBBBBBBBBBBBWOMDO',
    'OLMOWBBBBBBBBBBBBBBBBBBBBBBWOMDO',
    'OLMOWBBBBBBBBBBBBBBBBBBBBBBWOMDO',
    'OLMOWBBBBBBBBBBBBBBBBBBBBBBWOMDO',
    'OLMOWBBBBBBBBBBBBBBBBBBBBBBWOMDO',
    'OLMOWBBBBBBBBBBBBBBBBBBBBBBWOMDO',
    'OLMOWBBBBBBBBBBBBBBBBBBBBBBWOMDO',
    'OLMOWWWWWWWWWWWWWWWWWWWWWWWWOMDO',
    'OLMMOOOOOOOOOOOOOOOOOOOOOOOOMDDO',
    '.ODDDDDDDDDDDDDDDDDDDDDDDDDDDDO.',
    '..OODDDDDDDDDDDDDDDDDDDDDDDDOO..',
    '....OOOOOOOOOOOOOOOOOOOOOOOO....',
  ];
  blitMatrix(
    ctx,
    rim,
    {
      O: INK,
      L: p.wallLight,
      M: p.wallShade,
      D: '#7A766B',
      W: p.waterLight,
      B: p.waterDark,
    },
    ox,
    oy + 5,
  );

  // Animated water ripple highlights
  ctx.fillStyle = p.waterLight;
  const shift = frame % 2 === 0 ? 0 : 2;
  ctx.fillRect(ox + 7 + shift, oy + 11, 4, 1);
  ctx.fillRect(ox + 20 - shift, oy + 15, 5, 1);
  ctx.fillRect(ox + 9, oy + 16, 3, 1);

  // Central pixel coffee cup pedestal
  const cup = [
    '..OOOOOOOO..',
    '.OLCCCCCCLO.',
    '.OLKCCCCKLO.',
    '.OLLMMMMLLO.',
    '.OLMMMMMMDO.',
    '.OLMMMMMMDO.',
    '..ODDDDDDO..',
    '...OOOOOO...',
  ];
  blitMatrix(
    ctx,
    cup,
    {
      O: INK,
      L: '#FAF4E8',
      M: '#DED4C1',
      D: '#A89D8A',
      C: '#6B4226',
      K: '#8F5B38',
    },
    ox + 10,
    oy + 6,
  );
}

// ============================================================================
// 2. ROOF ICON MEDALLIONS (10x10 circular badges mounted on pitched roofs)
// ============================================================================

const MEDALLIONS: Record<BuildingStyle, readonly string[]> = {
  purple_roof: [
    '..OOOOOO..',
    '.OLLLLLLO.',
    'OL..YY..LO',
    'OL.YYYY.LO',
    'OL.YYYY.LO',
    'OL..YY..LO',
    'OL..DD..LO',
    '.O..DD..O.',
    '..OOOOOO..',
    '..........',
  ],
  blue_roof: [
    '..OOOOOO..',
    '.OLLLLLLO.',
    'OL..YY..LO',
    'OL.Y..Y.LO',
    'OLY....YLO',
    'OL.Y..Y.LO',
    'OL..YY..LO',
    '.OLLLLLLO.',
    '..OOOOOO..',
    '..........',
  ],
  amber_crates: [
    '..OOOOOO..',
    '.OLLLLLLO.',
    'OL.Y..Y.LO',
    'OL.Y..Y.LO',
    'OL.YYYY.LO',
    'OL.Y....LO',
    'OL.Y....LO',
    '.OLLLLLLO.',
    '..OOOOOO..',
    '..........',
  ],
  teal_lab: [
    '..OOOOOO..',
    '.OLLLLLLO.',
    'OL.Y....LO',
    'OL..Y...LO',
    'OL.Y.YYYLO',
    'OL......LO',
    'OL......LO',
    '.OLLLLLLO.',
    '..OOOOOO..',
    '..........',
  ],
  red_awning: [
    '..OOOOOO..',
    '.OLLLLLLO.',
    'OL...Y..LO',
    'OL..YY..LO',
    'OL.YYYY.LO',
    'OL...YY.LO',
    'OL...Y..LO',
    '.OLLLLLLO.',
    '..OOOOOO..',
    '..........',
  ],
  green_roof: [
    '..OOOOOO..',
    '.OLLLLLLO.',
    'OL.YYY..LO',
    'OLY...Y.LO',
    'OL.YYY..LO',
    'OL....Y.LO',
    'OL.....YLO',
    '.OLLLLLLO.',
    '..OOOOOO..',
    '..........',
  ],
  red_blue_breaker: [
    '..OOOOOO..',
    '.OLLLLLLO.',
    'OL..YY..LO',
    'OL.Y..Y.LO',
    'OL..YY..LO',
    'OL.Y..Y.LO',
    'OL..YY..LO',
    '.OLLLLLLO.',
    '..OOOOOO..',
    '..........',
  ],
  stone_columns: [
    '..OOOOOO..',
    '.OLLLLLLO.',
    'OL.YYYY.LO',
    'OLY....YLO',
    'OL.YYYY.LO',
    'OLY....YLO',
    'OL.YYYY.LO',
    '.OLLLLLLO.',
    '..OOOOOO..',
    '..........',
  ],
  teal_eye: [
    '..OOOOOO..',
    '.OLLLLLLO.',
    'OL......LO',
    'OL.YYYY.LO',
    'OLY.OO.YLO',
    'OL.YYYY.LO',
    'OL......LO',
    '.OLLLLLLO.',
    '..OOOOOO..',
    '..........',
  ],
  slate_yard: [
    '..OOOOOO..',
    '.OLLLLLLO.',
    'OL..YY..LO',
    'OL.YYYY.LO',
    'OL..YY..LO',
    'OL..YY..LO',
    'OL..YY..LO',
    '.OLLLLLLO.',
    '..OOOOOO..',
    '..........',
  ],
  plaza_fountain: [
    '..........',
    '..........',
    '..........',
    '..........',
    '..........',
    '..........',
    '..........',
    '..........',
    '..........',
    '..........',
  ],
};

function getBuildingRamp(style: BuildingStyle): ColorRamp {
  switch (style) {
    case 'purple_roof':
      return { dark: '#462D61', mid: '#6E4A94', light: '#936EBA', accent: '#E8D5FA' };
    case 'blue_roof':
      return { dark: '#23446E', mid: '#3B6FA8', light: '#6599D1', accent: '#D6EBFF' };
    case 'amber_crates':
      return { dark: '#6E441E', mid: '#A86E34', light: '#D19552', accent: '#FCE2B8' };
    case 'teal_lab':
      return { dark: '#1A4E4D', mid: '#2E7D7A', light: '#54ABA7', accent: '#CCF5F2' };
    case 'red_awning':
      return { dark: '#752520', mid: '#B54038', light: '#DC6960', accent: '#FAF3E6' };
    case 'green_roof':
      return { dark: '#234D34', mid: '#3B7D55', light: '#61A87C', accent: '#D4F5E0' };
    case 'red_blue_breaker':
      return { dark: '#732622', mid: '#B3433B', light: '#4772A8', accent: '#F7D874' };
    case 'stone_columns':
      return { dark: '#4A5057', mid: '#717982', light: '#9CA4AD', accent: '#E3E7EB' };
    case 'teal_eye':
      return { dark: '#1E4C59', mid: '#35788C', light: '#5EA3B8', accent: '#D4F2FA' };
    case 'slate_yard':
    default:
      return { dark: '#393E45', mid: '#5B626B', light: '#828A94', accent: '#E0C47E' };
  }
}

// ============================================================================
// 3. 16-BIT PIXEL BUILDINGS (64x56 base px -> rendered 2x = 128x112 px)
// ============================================================================

export function drawPixelBuilding(
  ctx: CanvasRenderingContext2D,
  style: BuildingStyle,
  p: TownPalette,
  ox: number,
  oy: number,
  working: boolean,
  animFrame: number,
): void {
  const W = 64;
  const H = 56;
  const ramp = getBuildingRamp(style);
  const roofH = 22;

  // Ground drop shadow (bottom-right offset)
  ctx.fillStyle = 'rgba(15, 13, 22, 0.30)';
  ctx.fillRect(ox + 5, oy + H - 4, W - 2, 6);

  // Outer building body ink outline
  ctx.fillStyle = INK;
  ctx.fillRect(ox + 3, oy + roofH - 2, W - 6, H - roofH);

  // Textured facade (brick / wood planks / stone columns)
  ctx.fillStyle = p.wallLight;
  ctx.fillRect(ox + 4, oy + roofH - 1, W - 8, H - roofH - 2);

  // Top-left wall highlight bevel & bottom shade
  ctx.fillStyle = '#FFFFFF';
  ctx.globalAlpha = 0.22;
  ctx.fillRect(ox + 4, oy + roofH - 1, 2, H - roofH - 4);
  ctx.globalAlpha = 1;
  ctx.fillStyle = p.wallShade;
  ctx.fillRect(ox + 4, oy + H - 7, W - 8, 4);

  // Facade texture pattern
  if (style === 'amber_crates') {
    // Horizontal timber planks
    ctx.fillStyle = p.wallShade;
    for (let py = oy + roofH + 3; py < oy + H - 6; py += 4) {
      ctx.fillRect(ox + 4, py, W - 8, 1);
    }
  } else if (style === 'stone_columns') {
    // Classical stone columns
    for (const cx of [7, 17, 43, 53]) {
      ctx.fillStyle = INK;
      ctx.fillRect(ox + cx, oy + roofH, 5, H - roofH - 3);
      ctx.fillStyle = '#B8BEC4';
      ctx.fillRect(ox + cx + 1, oy + roofH + 1, 2, H - roofH - 5);
      ctx.fillStyle = '#8B9299';
      ctx.fillRect(ox + cx + 3, oy + roofH + 1, 1, H - roofH - 5);
    }
  } else {
    // Subtle staggered pixel brickwork
    ctx.fillStyle = p.wallShade;
    for (let row = 0; row < 6; row++) {
      const py = oy + roofH + 2 + row * 5;
      const offset = row % 2 === 0 ? 0 : 4;
      for (let px = ox + 6 + offset; px < ox + W - 8; px += 9) {
        ctx.fillRect(px, py, 5, 1);
      }
    }
  }

  // Pitched overhanging roof with staggered shingles + ridge cap
  for (let ry = 0; ry < roofH; ry++) {
    const inset = ry < 4 ? 4 - ry : 0;
    const rx = ox + inset;
    const rw = W - inset * 2;

    // Ink outline on roof edges
    ctx.fillStyle = INK;
    ctx.fillRect(rx, oy + ry, rw, 1);

    if (ry >= 1 && ry < roofH - 1) {
      const fill =
        ry <= 3
          ? ramp.light
          : ry >= roofH - 4
            ? ramp.dark
            : ramp.mid;
      ctx.fillStyle = fill;
      ctx.fillRect(rx + 1, oy + ry, rw - 2, 1);

      // Red/white striped awning for Test Runner Arena
      if (style === 'red_awning') {
        for (let sx = rx + 3; sx < rx + rw - 4; sx += 8) {
          ctx.fillStyle = ramp.accent ?? '#FAF3E6';
          ctx.fillRect(sx, oy + ry, 4, 1);
        }
      } else if (style === 'red_blue_breaker') {
        // Split red/blue circuit breaker roof
        ctx.fillStyle = ry <= 3 ? '#6599D1' : ry >= roofH - 4 ? '#23446E' : '#3B6FA8';
        ctx.fillRect(ox + Math.floor(W / 2), oy + ry, Math.floor(W / 2) - inset - 1, 1);
      } else if (ry > 4 && ry < roofH - 3 && ry % 3 === 0) {
        // Staggered roof shingle notches
        ctx.fillStyle = ramp.dark;
        const shift = (ry / 3) % 2 === 0 ? 0 : 3;
        for (let sx = rx + 2 + shift; sx < rx + rw - 3; sx += 6) {
          ctx.fillRect(sx, oy + ry, 3, 1);
        }
      }
    }
  }

  // Roof ridge highlight cap
  ctx.fillStyle = ramp.accent ?? ramp.light;
  ctx.fillRect(ox + 6, oy + 2, W - 12, 1);
  // Under-eave shadow line on facade
  ctx.fillStyle = 'rgba(29, 26, 38, 0.35)';
  ctx.fillRect(ox + 4, oy + roofH, W - 8, 2);

  // Roof-mounted circular pixel icon medallion
  const med = MEDALLIONS[style];
  blitMatrix(
    ctx,
    med,
    {
      O: INK,
      L: '#2C2836',
      Y: ramp.accent ?? '#FCE8A6',
      D: '#948B7D',
    },
    ox + 27,
    oy + 6,
  );

  // Cutaway / Open-Front Workshop Bay for active buildings!
  const hasCutaway =
    working &&
    (style === 'purple_roof' ||
      style === 'blue_roof' ||
      style === 'amber_crates' ||
      style === 'red_awning');

  if (hasCutaway) {
    drawCutawayWorkshopBay(ctx, style, ox + 10, oy + roofH + 5, animFrame);
  } else {
    // Recessed wooden door with brass knob
    const dx = ox + 26;
    const dy = oy + H - 18;
    ctx.fillStyle = INK;
    ctx.fillRect(dx, dy, 12, 16);
    ctx.fillStyle = '#754C29';
    ctx.fillRect(dx + 1, dy + 1, 10, 14);
    ctx.fillStyle = '#99663B';
    ctx.fillRect(dx + 2, dy + 2, 4, 12);
    ctx.fillStyle = '#F2C96B'; // brass knob
    ctx.fillRect(dx + 9, dy + 8, 2, 2);

    // Multi-pane recessed windows (warm yellow glow when WORKING, blue-gray when IDLE)
    for (const wx of [ox + 8, ox + 44]) {
      const wy = oy + roofH + 6;
      ctx.fillStyle = INK;
      ctx.fillRect(wx, wy, 12, 12);
      ctx.fillStyle = working ? p.windowLit : p.windowIdle;
      ctx.fillRect(wx + 1, wy + 1, 10, 10);
      if (working) {
        ctx.fillStyle = p.windowLitGlow;
        ctx.fillRect(wx + 2, wy + 2, 4, 4);
      } else {
        ctx.fillStyle = '#7B8E9B';
        ctx.fillRect(wx + 2, wy + 2, 3, 2);
      }
      // Cross muntin bars
      ctx.fillStyle = INK;
      ctx.fillRect(wx + 5, wy + 1, 2, 10);
      ctx.fillRect(wx + 1, wy + 5, 10, 2);
      // Window sill
      ctx.fillStyle = p.wallShade;
      ctx.fillRect(wx - 1, wy + 12, 14, 2);
    }
  }
}

/**
 * Draws an animated 44x24 cutaway open-front workshop bay inside active buildings:
 * - Agy / Copilot: tiny seated pixel devs at glowing flickering monitors
 * - Git Worktree Yard: moving pixel crates on workbench
 * - Test Runner Arena: animated pixel treadmill runner
 */
function drawCutawayWorkshopBay(
  ctx: CanvasRenderingContext2D,
  style: BuildingStyle,
  ox: number,
  oy: number,
  animFrame: number,
): void {
  // Recessed dark interior room
  ctx.fillStyle = INK;
  ctx.fillRect(ox, oy, 44, 23);
  ctx.fillStyle = '#2A2535';
  ctx.fillRect(ox + 1, oy + 1, 42, 21);
  // Warm interior floor
  ctx.fillStyle = '#4B3E36';
  ctx.fillRect(ox + 1, oy + 16, 42, 6);

  const f = animFrame % 2;

  if (style === 'purple_roof' || style === 'blue_roof') {
    // Two glowing desks + tiny seated pixel devs typing
    for (const dx of [4, 24]) {
      // Desk
      ctx.fillStyle = '#8C6239';
      ctx.fillRect(ox + dx, oy + 13, 16, 4);
      // Monitor
      ctx.fillStyle = INK;
      ctx.fillRect(ox + dx + 3, oy + 6, 10, 7);
      ctx.fillStyle = f === 0 ? '#7EE8C0' : '#9CF5D4';
      ctx.fillRect(ox + dx + 4, oy + 7, 8, 5);
      // Tiny seated pixel dev head + bobbing hands
      ctx.fillStyle = '#F2D2B6';
      ctx.fillRect(ox + dx + 6, oy + 11 + f, 4, 3);
      ctx.fillStyle = style === 'purple_roof' ? '#8C66AD' : '#4580C4';
      ctx.fillRect(ox + dx + 5, oy + 14 + f, 6, 4);
    }
  } else if (style === 'amber_crates') {
    // Stacked wooden crates shifting slightly
    const shift = f * 2;
    for (const [cx, cy] of [
      [5 + shift, 11],
      [16, 11],
      [10, 4],
      [29 - shift, 11],
    ]) {
      ctx.fillStyle = INK;
      ctx.fillRect(ox + cx!, oy + cy!, 9, 9);
      ctx.fillStyle = '#C48A47';
      ctx.fillRect(ox + cx! + 1, oy + cy! + 1, 7, 7);
      ctx.fillStyle = '#8C5B28';
      ctx.fillRect(ox + cx! + 2, oy + cy! + 4, 5, 1);
    }
  } else if (style === 'red_awning') {
    // Treadmill + animated pixel runner
    ctx.fillStyle = '#555E6B';
    ctx.fillRect(ox + 10, oy + 16, 24, 3);
    ctx.fillStyle = f === 0 ? '#6CE08F' : '#F2D26B';
    ctx.fillRect(ox + 12 + f * 3, oy + 17, 16, 1);
    // Runner sprite
    const ry = oy + 6 - f;
    ctx.fillStyle = '#F2D2B6';
    ctx.fillRect(ox + 20, ry, 4, 4);
    ctx.fillStyle = '#D94B43';
    ctx.fillRect(ox + 19, ry + 4, 6, 5);
    ctx.fillStyle = INK;
    ctx.fillRect(ox + 19 + f * 2, ry + 9, 2, 3);
    ctx.fillRect(ox + 23 - f * 2, ry + 9, 2, 3);
  }
}

// ============================================================================
// 4. EXPRESSIVE 16x24 PIXEL CHARACTERS (4-FRAME WALK + WORK + COFFEE IDLE)
// ============================================================================

export function drawPixelCharacter(
  ctx: CanvasRenderingContext2D,
  provider: AgentTownProvider,
  dir: FacingDir,
  frame: number,
  mode: 'walk' | 'work' | 'coffee',
  ox: number,
  oy: number,
): void {
  const pal: Record<string, string> =
    provider === 'agy'
      ? {
          O: INK,
          H: '#5C3B80', // planner hood dark
          h: '#8E62BD', // planner hood highlight
          B: '#6E4A94', // jacket mid
          b: '#9A76C2', // jacket highlight
          T: '#E8D5FA', // trim/visor
          P: '#3A2E47', // pants
          K: '#F2CFA8', // skin
          k: '#D4A57B', // skin shade
          G: '#3E2B1E', // backpack
          C: '#FAF4E8', // coffee mug
          W: '#6B4226', // coffee liquid
        }
      : provider === 'copilot'
        ? {
            O: INK,
            H: '#B83B35', // red cap
            h: '#E0605A',
            B: '#2E629E', // cobalt jacket
            b: '#548ED1',
            T: '#D6EBFF',
            P: '#28364A',
            K: '#F2CFA8',
            k: '#D4A57B',
            G: '#475569',
            C: '#FAF4E8',
            W: '#6B4226',
          }
        : provider === 'claude'
          ? {
              O: INK,
              H: '#A85428', // warm terracotta cap/hood
              h: '#DA7746',
              B: '#C46838', // Claude terracotta hoodie
              b: '#E69163',
              T: '#FAF0DC', // cream headphones
              P: '#3D2B22',
              K: '#F2CFA8',
              k: '#D4A57B',
              G: '#593A2B',
              C: '#FAF4E8',
              W: '#6B4226',
            }
          : provider === 'cursor'
            ? {
                O: INK,
                H: '#1E293B', // obsidian cap
                h: '#38BDF8', // cyan visor highlight
                B: '#263244', // obsidian jacket
                b: '#475569',
                T: '#38BDF8', // electric cyan trim
                P: '#171E29',
                K: '#F2CFA8',
                k: '#D4A57B',
                G: '#0F172A',
                C: '#FAF4E8',
                W: '#6B4226',
              }
            : provider === 'codex'
              ? {
                  O: INK,
                  H: '#1E5E3E', // emerald cap
                  h: '#3FB950',
                  B: '#247A4E', // emerald bomber jacket
                  b: '#49B878',
                  T: '#E6EDF3', // crisp white trim
                  P: '#1E2E26',
                  K: '#F2CFA8',
                  k: '#D4A57B',
                  G: '#2D3A34',
                  C: '#FAF4E8',
                  W: '#6B4226',
                }
              : provider === 'gemini'
                ? {
                    O: INK,
                    H: '#2E4CB8', // indigo cap
                    h: '#6E94FF',
                    B: '#3B66D9', // indigo/sky tunic
                    b: '#709BFF',
                    T: '#F7D266', // star-gold trim
                    P: '#232F59',
                    K: '#F2CFA8',
                    k: '#D4A57B',
                    G: '#2A3561',
                    C: '#FAF4E8',
                    W: '#6B4226',
                  }
                : {
                    O: INK,
                    H: '#D4A32A', // yellow hard hat (pty)
                    h: '#F7D266',
                    B: '#25706D', // teal lab coat
                    b: '#48A39F',
                    T: '#F7D266',
                    P: '#2B3A3A',
                    K: '#F2CFA8',
                    k: '#D4A57B',
                    G: '#6B4E37',
                    C: '#FAF4E8',
                    W: '#6B4226',
                  };

  // Ground oval drop shadow
  ctx.fillStyle = 'rgba(15, 13, 22, 0.32)';
  ctx.fillRect(ox + 3, oy + 21, 10, 2);

  const stepBob = frame === 1 || frame === 3 ? -1 : 0;
  const leftSwing = frame === 1 ? -1 : frame === 3 ? 1 : 0;
  const rightSwing = -leftSwing;

  const headDown: readonly string[] = [
    '....OOOOOOOO....',
    '...OHhhhhhhHO...',
    '..OHHHHHHHHHHO..',
    '..OOTTTTTTTTOO..',
    '..OKKKKKKKKKKO..',
    '..OKOKKKKKOKKO..',
    '..OKKKKKKKKKKO..',
    '...OkkKKKKkkO...',
    '....OOOOOOOO....',
  ];

  const headUp: readonly string[] = [
    '....OOOOOOOO....',
    '...OHhhhhhhHO...',
    '..OHHHHHHHHHHO..',
    '..OHHHHHHHHHHO..',
    '..OHHHHHHHHHHO..',
    '..OHHhhhhhhHHO..',
    '...OHHHHHHHHO...',
    '....OOOOOOOO....',
    '................',
  ];

  const headLeft: readonly string[] = [
    '....OOOOOOOO....',
    '...OHhhhhhhHO...',
    '.OOHHHHHHHHHHO..',
    '..OOKKKKKKKHHO..',
    '..OKOKKKKKKHHO..',
    '..OKKKKKKKKHHO..',
    '...OkkKKKKkHO...',
    '....OOOOOOOO....',
    '................',
  ];

  const headRight: readonly string[] = [
    '....OOOOOOOO....',
    '...OHhhhhhhHO...',
    '..OHHHHHHHHHHOO.',
    '..OHHKKKKKKKOO..',
    '..OHHKKKKKOKKO..',
    '..OHHKKKKKKKOO..',
    '...OHkKKKKkkO...',
    '....OOOOOOOO....',
    '................',
  ];

  const head =
    dir === 'up' ? headUp : dir === 'left' ? headLeft : dir === 'right' ? headRight : headDown;
  blitMatrix(ctx, head, pal, ox, oy + 1 + stepBob);

  // Backpack visible on side/back views
  if (dir === 'up') {
    ctx.fillStyle = INK;
    ctx.fillRect(ox + 4, oy + 11 + stepBob, 8, 6);
    ctx.fillStyle = pal.G!;
    ctx.fillRect(ox + 5, oy + 12 + stepBob, 6, 4);
  } else if (dir === 'left') {
    ctx.fillStyle = INK;
    ctx.fillRect(ox + 11, oy + 11 + stepBob, 3, 6);
    ctx.fillStyle = pal.G!;
    ctx.fillRect(ox + 12, oy + 12 + stepBob, 1, 4);
  } else if (dir === 'right') {
    ctx.fillStyle = INK;
    ctx.fillRect(ox + 2, oy + 11 + stepBob, 3, 6);
    ctx.fillStyle = pal.G!;
    ctx.fillRect(ox + 3, oy + 12 + stepBob, 1, 4);
  }

  // Torso jacket with 3-tone highlight + belt/trim
  const torso: readonly string[] = [
    '...OOOOOOOOOO...',
    '..ObbBBBBBBBBO..',
    '..ObbBBTTBBBBO..',
    '..ObbBBBBBBBBO..',
    '..OBBTTTTTTBBO..',
    '...OOOOOOOOOO...',
  ];
  blitMatrix(ctx, torso, pal, ox, oy + 10 + stepBob);

  // Animated arms (typing bob in 'work', holding steaming coffee cup in 'coffee')
  if (mode === 'coffee') {
    ctx.fillStyle = INK;
    ctx.fillRect(ox + 11, oy + 12 + stepBob, 4, 4);
    ctx.fillStyle = pal.C!;
    ctx.fillRect(ox + 12, oy + 13 + stepBob, 2, 2);
    ctx.fillStyle = pal.W!;
    ctx.fillRect(ox + 12, oy + 12 + stepBob, 2, 1);
  } else if (mode === 'work') {
    const armY = oy + 11 + (frame % 2 === 0 ? 0 : 1);
    ctx.fillStyle = pal.K!;
    ctx.fillRect(ox + 2, armY, 2, 2);
    ctx.fillRect(ox + 12, armY + (frame % 2 === 0 ? 1 : 0), 2, 2);
  }

  // Animated walking legs
  const legY = oy + 16;
  ctx.fillStyle = INK;
  ctx.fillRect(ox + 4, legY + Math.max(0, leftSwing), 3, 5);
  ctx.fillRect(ox + 9, legY + Math.max(0, rightSwing), 3, 5);
  ctx.fillStyle = pal.P!;
  ctx.fillRect(ox + 5, legY + Math.max(0, leftSwing), 1, 4);
  ctx.fillRect(ox + 10, legY + Math.max(0, rightSwing), 1, 4);
}
