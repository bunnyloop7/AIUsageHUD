import { themeOf, type Appearance, type Lang } from "./view.ts";

export interface Accessibility {
  reduceTransparency: boolean;
  increaseContrast: boolean;
  reduceMotion: boolean;
}

const systemDark = matchMedia("(prefers-color-scheme: dark)");
const systemContrast = matchMedia("(prefers-contrast: more)");
const systemSeeThrough = matchMedia("(prefers-reduced-transparency: reduce)");
const forcedColors = matchMedia("(forced-colors: active)");
let painted: () => void = () => {};
let wanted: { appearance: Appearance; highContrast: boolean } = { appearance: "auto", highContrast: false };
let nativeA11y: Accessibility = { reduceTransparency: false, increaseContrast: false, reduceMotion: false };

function paint(): void {
  const t = themeOf(
    wanted.appearance,
    wanted.highContrast,
    systemDark.matches,
    systemContrast.matches || nativeA11y.increaseContrast,
  );
  const root = document.documentElement;
  root.classList.toggle("dark", t.dark);
  root.classList.toggle("contrast", t.contrast);
  root.classList.toggle("reduce-transparency", nativeA11y.reduceTransparency);
  root.classList.toggle("reduce-motion", nativeA11y.reduceMotion);
  painted();
}

export function onPaint(listener: () => void): void {
  painted = listener;
}

export function solidForced(): boolean {
  const classes = document.documentElement.classList;
  return classes.contains("contrast") || classes.contains("reduce-transparency") || systemSeeThrough.matches || forcedColors.matches;
}

systemDark.addEventListener("change", paint);
systemContrast.addEventListener("change", paint);
systemSeeThrough.addEventListener("change", paint);
forcedColors.addEventListener("change", paint);

export function applyAccessibility(next?: Accessibility): void {
  if (next) nativeA11y = next;
  paint();
}

export function applyTheme(appearance: Appearance, highContrast: boolean, platform: string, lang: Lang): void {
  wanted = { appearance, highContrast };
  const root = document.documentElement;
  root.lang = lang;
  root.classList.add(`platform-${platform}`);
  paint();
}
