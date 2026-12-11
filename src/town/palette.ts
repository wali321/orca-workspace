import type { ThemeMode } from '../store/workspaceStore';

export interface TownPalette {
  grassBase: string;
  grassLight: string;
  grassShade: string;
  hedgeDark: string;
  hedgeMid: string;
  hedgeLight: string;
  roadBase: string;
  roadTile: string;
  roadEdge: string;
  plazaStone: string;
  plazaBorder: string;
  wallLight: string;
  wallShade: string;
  inkOutline: string;
  windowIdle: string;
  windowLit: string;
  windowLitGlow: string;
  signBg: string;
  signText: string;
  pillIdleBg: string;
  pillIdleText: string;
  pillWorkBg: string;
  pillWorkText: string;
  pillWarnBg: string;
  pillWarnText: string;
  lampGlow: string;
  waterDark: string;
  waterLight: string;
  steam: string;
  flowerA: string;
  flowerB: string;
  flowerC: string;
}

export function getTownPalette(theme: ThemeMode): TownPalette {
  if (theme === 'dark') {
    return {
      grassBase: '#273A2B',
      grassLight: '#2F4634',
      grassShade: '#1F2F23',
      hedgeDark: '#162419',
      hedgeMid: '#1F3524',
      hedgeLight: '#2B4A32',
      roadBase: '#4B4B48',
      roadTile: '#5A5A56',
      roadEdge: '#363633',
      plazaStone: '#53524C',
      plazaBorder: '#3C3B36',
      wallLight: '#CFC8BA',
      wallShade: '#A9A192',
      inkOutline: '#121412',
      windowIdle: '#34414B',
      windowLit: '#F4D57A',
      windowLitGlow: '#FCE8A6',
      signBg: '#1C1E1C',
      signText: '#E7E3D8',
      pillIdleBg: '#222422',
      pillIdleText: '#9B988E',
      pillWorkBg: '#1E4D3B',
      pillWorkText: '#E6F5EE',
      pillWarnBg: '#6B2420',
      pillWarnText: '#FBE4E2',
      lampGlow: 'rgba(244, 213, 122, 0.28)',
      waterDark: '#2E5B73',
      waterLight: '#5C98B8',
      steam: '#DCD8CE',
      flowerA: '#D97B7B',
      flowerB: '#E2C66E',
      flowerC: '#86B3D1',
    };
  }

  return {
    grassBase: '#7BA868',
    grassLight: '#8CB877',
    grassShade: '#699457',
    hedgeDark: '#365632',
    hedgeMid: '#487042',
    hedgeLight: '#5C8A53',
    roadBase: '#D5CBB8',
    roadTile: '#E3DAC8',
    roadEdge: '#AFA490',
    plazaStone: '#E4DCCB',
    plazaBorder: '#B9AE9A',
    wallLight: '#F6F1E6',
    wallShade: '#DDD4C3',
    inkOutline: '#1B211B',
    windowIdle: '#5B6C78',
    windowLit: '#F7D266',
    windowLitGlow: '#FFF0B8',
    signBg: '#232923',
    signText: '#FAF7F0',
    pillIdleBg: '#EFE9DC',
    pillIdleText: '#6A7168',
    pillWorkBg: '#1E4D3B',
    pillWorkText: '#FAF7F0',
    pillWarnBg: '#8E2A23',
    pillWarnText: '#FAF7F0',
    lampGlow: 'rgba(247, 210, 102, 0.16)',
    waterDark: '#4D89A8',
    waterLight: '#84BFD9',
    steam: '#FAF7F0',
    flowerA: '#D66565',
    flowerB: '#E8C55A',
    flowerC: '#FAF7F0',
  };
}
