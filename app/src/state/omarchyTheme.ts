import { create } from 'zustand';
import { desktop, type OmarchyThemePalette } from '@/desktop';

interface OmarchyThemeState {
  palette: OmarchyThemePalette | null;
}

export const useOmarchyTheme = create<OmarchyThemeState>()(() => ({
  palette: null,
}));

function hexToRgbTuple(hex: string): string {
  const clean = hex.replace('#', '');
  const r = parseInt(clean.slice(0, 2), 16);
  const g = parseInt(clean.slice(2, 4), 16);
  const b = parseInt(clean.slice(4, 6), 16);
  if (Number.isNaN(r) || Number.isNaN(g) || Number.isNaN(b)) return '13, 5, 9';
  return `${r}, ${g}, ${b}`;
}

function rgba(hex: string, alpha: number): string {
  return `rgba(${hexToRgbTuple(hex)}, ${alpha})`;
}

/** Applies the active Omarchy palette to all CSS design tokens on `:root`. */
export function applyOmarchyTheme(palette: OmarchyThemePalette): void {
  const root = document.documentElement;
  const style = root.style;
  const isLight = palette.mode === 'light';

  root.dataset.theme = isLight ? 'light' : 'dark';
  style.colorScheme = isLight ? 'light' : 'dark';

  style.setProperty('--pageBG', palette.background);
  style.setProperty('--pageBG-rgb', hexToRgbTuple(palette.background));

  style.setProperty('--systemPrimary', rgba(palette.foreground, isLight ? 0.92 : 0.94));
  style.setProperty('--systemSecondary', rgba(palette.darkForeground, isLight ? 0.85 : 0.86));
  style.setProperty('--systemTertiary', rgba(palette.muted, 0.92));
  style.setProperty('--systemQuaternary', rgba(palette.foreground, isLight ? 0.14 : 0.13));
  style.setProperty('--systemQuinary', rgba(palette.foreground, isLight ? 0.07 : 0.07));

  style.setProperty('--systemPrimary-onDark', rgba(palette.brightForeground, 0.94));
  style.setProperty('--systemSecondary-onDark', rgba(palette.lightForeground, 0.72));
  style.setProperty('--systemTertiary-onDark', rgba(palette.darkForeground, 0.56));

  style.setProperty('--keyColor', palette.accent);
  style.setProperty('--keyColor-rgb', hexToRgbTuple(palette.accent));
  style.setProperty('--keyColor-rollover', `color-mix(in srgb, ${palette.accent} 85%, ${palette.brightForeground})`);
  style.setProperty('--keyColor-pressed', `color-mix(in srgb, ${palette.accent} 80%, ${palette.darkerBackground})`);
  style.setProperty('--keyColorBG', palette.accent);
  style.setProperty('--selectionColor', palette.selection);

  style.setProperty('--systemRed', palette.red);
  style.setProperty('--systemGreen', palette.green);
  style.setProperty('--systemBlue', palette.blue);
  style.setProperty('--contextMenuOverrideTextColor', palette.red);

  style.setProperty('--systemGray', palette.muted);
  style.setProperty('--systemGray2', `color-mix(in srgb, ${palette.muted} 70%, ${palette.background})`);
  style.setProperty('--systemGray3', `color-mix(in srgb, ${palette.lighterBackground} 65%, ${palette.muted})`);
  style.setProperty('--systemGray4', `color-mix(in srgb, ${palette.lighterBackground} 85%, ${palette.muted})`);
  style.setProperty('--systemGray5', palette.lighterBackground);
  style.setProperty('--systemGray6', palette.darkBackground);

  style.setProperty('--labelDivider', rgba(palette.foreground, isLight ? 0.14 : 0.12));
  style.setProperty('--vibrantDivider', rgba(palette.darkForeground, isLight ? 0.24 : 0.2));

  style.setProperty('--glassMaterialBackground', rgba(palette.lighterBackground, isLight ? 0.78 : 0.68));
  style.setProperty('--glassMaterialShadowColor', rgba(palette.darkerBackground, isLight ? 0.18 : 0.45));
  style.setProperty('--glassMaterialInnerStroke', palette.foreground);
  style.setProperty('--glassMaterialInnerStrokeAlpha', isLight ? '0.1' : '0.16');
  style.setProperty('--liquidGlassTint', rgba(palette.lighterBackground, isLight ? 0.18 : 0.22));

  style.setProperty('--systemStandardThinMaterialSover', rgba(palette.lighterBackground, isLight ? 0.64 : 0.56));
  style.setProperty('--systemStandardThickMaterialSover', rgba(palette.lighterBackground, isLight ? 0.86 : 0.8));
  style.setProperty('--menuMaterialBackground', rgba(palette.darkBackground, isLight ? 0.88 : 0.82));
  style.setProperty('--systemHeaderMaterialSover', rgba(palette.background, 0.86));

  style.setProperty('--navSidebarSelectedState', rgba(palette.accent, isLight ? 0.18 : 0.16));
  style.setProperty('--tracklistHoverColor', rgba(palette.foreground, isLight ? 0.06 : 0.07));
  style.setProperty('--shelfBG', rgba(palette.lighterBackground, 0.62));
  style.setProperty('--opaqueShelfBG', palette.lighterBackground);
  style.setProperty('--footerBg', palette.darkBackground);
  style.setProperty('--genericJoeColor', palette.lighterBackground);
  style.setProperty('--modalScrimColor', rgba(palette.darkerBackground, 0.64));
  style.setProperty('--searchBarBorderColor', rgba(palette.foreground, 0.16));
  style.setProperty('--segmentedControlBG', rgba(palette.lighterBackground, 0.8));
  style.setProperty('--segmentedControlSelectedBG', palette.background);
  style.setProperty('--button-pill-color', palette.darkerBackground);
  style.setProperty('--button-pill-background-color', palette.accent);
  style.setProperty('--radiosityShadowColor', rgba(palette.darkerBackground, isLight ? 0.2 : 0.42));
  style.setProperty('--dialogShadowColor', rgba(palette.darkerBackground, 0.68));
  style.setProperty('--containerInnerStroke', palette.foreground);
  style.setProperty('--containerInnerStrokeAlpha', isLight ? '0.12' : '0.18');
  style.setProperty('--skeleton-fill', rgba(palette.lighterBackground, 0.65));
  style.setProperty('--skeleton-shimmer', rgba(palette.foreground, 0.12));

  useOmarchyTheme.setState({ palette });
}

/** Loads the active Omarchy theme from Electron and subscribes to live theme swaps. */
export function startOmarchyThemeSync(): () => void {
  const api = desktop?.theme;
  if (!api) return () => {};
  let disposed = false;

  void api.get().then((palette) => {
    if (!disposed && palette) applyOmarchyTheme(palette);
  }).catch(() => {});

  const off = api.onChange((palette) => {
    if (!disposed && palette) applyOmarchyTheme(palette);
  });

  return () => {
    disposed = true;
    off();
  };
}
