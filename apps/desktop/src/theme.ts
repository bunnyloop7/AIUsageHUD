import { themeOf, type Appearance, type Lang } from "./view.ts";

const systemDark = matchMedia("(prefers-color-scheme: dark)");
const systemContrast = matchMedia("(prefers-contrast: more)");
let wanted: { appearance: Appearance; highContrast: boolean } = { appearance: "auto", highContrast: false };

function paint(): void {
  const t = themeOf(wanted.appearance, wanted.highContrast, systemDark.matches, systemContrast.matches);
  const root = document.documentElement;
  root.classList.toggle("dark", t.dark);
  root.classList.toggle("contrast", t.contrast);
}

systemDark.addEventListener("change", paint);
systemContrast.addEventListener("change", paint);

export function applyTheme(appearance: Appearance, highContrast: boolean, platform: string, lang: Lang): void {
  wanted = { appearance, highContrast };
  const root = document.documentElement;
  root.lang = lang;
  root.classList.add(`platform-${platform}`);
  paint();
}