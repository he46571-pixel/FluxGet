import type { AppTheme, MotionIntensity, SpeedSmoothingMode } from '../ipc/types';

export interface AppThemeMeta {
  readonly id: AppTheme;
  readonly label: string;
  readonly shortLabel: string;
  readonly description: string;
  readonly isLight: boolean;
  readonly swatchClass: string;
}

export const APP_THEMES: readonly AppThemeMeta[] = [
  {
    id: 'dark',
    label: '太空灰深色',
    shortLabel: '太空灰',
    description: 'Obsidian Sequoia Glass · 電光藍與極光青流速',
    isLight: false,
    swatchClass: 'theme-swatch-dark',
  },
  {
    id: 'light',
    label: '冰川銀淺色',
    shortLabel: '冰川銀',
    description: 'Glacial Silver Ice · 明亮純淨毛玻璃工作站',
    isLight: true,
    swatchClass: 'theme-swatch-light',
  },
  {
    id: 'latte',
    label: '海鹽焦糖拿鐵',
    shortLabel: '焦糖拿鐵',
    description: '01 奶油奶茶系 · 暖焦糖波浪進度與抹茶綠速錶',
    isLight: true,
    swatchClass: 'theme-swatch-latte',
  },
  {
    id: 'mocha',
    label: '深焙黑糖焙茶',
    shortLabel: '黑糖焙茶',
    description: '03 可可奶茶系 · 深焙琥珀流光與薄荷綠遙測',
    isLight: false,
    swatchClass: 'theme-swatch-mocha',
  },
] as const;

export const THEME_CYCLE_ORDER: readonly AppTheme[] = ['dark', 'light', 'latte', 'mocha'];

export function isValidAppTheme(value: unknown): value is AppTheme {
  return value === 'dark' || value === 'light' || value === 'latte' || value === 'mocha';
}

export function isLightTheme(theme: AppTheme): boolean {
  return theme === 'light' || theme === 'latte';
}

export function getAppThemeMeta(theme: AppTheme): AppThemeMeta {
  return APP_THEMES.find((item) => item.id === theme) ?? APP_THEMES[0];
}

export interface SpeedSmoothingOption {
  readonly id: SpeedSmoothingMode;
  readonly label: string;
  readonly badgeText: string;
  readonly description: string;
}

export const SPEED_SMOOTHING_OPTIONS: readonly SpeedSmoothingOption[] = [
  {
    id: 'fast',
    label: '靈敏模式 (1.5s 滑動窗)',
    badgeText: '穩定平滑 · 1.5s 靈敏',
    description: '較快跟隨網速突升或下降，同時維持基礎毛刺抑噪',
  },
  {
    id: 'balanced',
    label: '平衡模式 (3s 滑動窗・預設推薦)',
    badgeText: '穩定平滑 · 3s 平衡',
    description: '兼顧即時體感與數字穩重，適合多線程 HTTP／BT 下載',
  },
  {
    id: 'smooth',
    label: '超穩模式 (5s 長窗穩態)',
    badgeText: '極致穩態 · 5s 超穩',
    description: '最大化抑制瞬時網路波動，速度與 ETA 倒數最平順',
  },
] as const;

export function getSpeedSmoothingMeta(mode?: SpeedSmoothingMode): SpeedSmoothingOption {
  return SPEED_SMOOTHING_OPTIONS.find((item) => item.id === mode) ?? SPEED_SMOOTHING_OPTIONS[1];
}

export interface MotionIntensityOption {
  readonly id: MotionIntensity;
  readonly label: string;
  readonly description: string;
}

export const MOTION_INTENSITY_OPTIONS: readonly MotionIntensityOption[] = [
  {
    id: 'full',
    label: '完整動感（推薦）',
    description: '流光波浪進度、平滑貝茲波形、滾動數字與彈性微互動',
  },
  {
    id: 'balanced',
    label: '柔和順滑',
    description: '保留柔和波形與緩慢波紋，降低高光光暈與閃動感',
  },
  {
    id: 'reduced',
    label: '精簡省電',
    description: '停用持續性動畫與數字滾動插值，最低 GPU 與電量消耗',
  },
] as const;

export const KINETIC_LABELS = {
  telemetryTitle: '全域穩態下載速率',
  threadTitle: '活躍執行緒',
  threadSubtitle: '併發吞吐最佳化',
  collapseLabel: '收合',
  expandLabel: '展開即時波形',
  idleBannerHint: '待命中 · 下載啟動後自動展現即時速率波形與執行緒活力',
  steadyBadge: '穩態',
} as const;
