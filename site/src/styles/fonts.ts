// SPDX-License-Identifier: Apache-2.0

// Self-hosted fonts (OFL-1.1, src/styles/fonts.css). The latin file of the
// text face is preloaded so first paint uses it. It is the same file the
// @font-face rule points at, so Vite emits one asset: no double download.
import interLatin from "../../node_modules/@fontsource-variable/inter/files/inter-latin-wght-normal.woff2?url";

export const fontPreloads = [interLatin].map((href) => ({
  rel: "preload",
  href,
  as: "font",
  type: "font/woff2",
  crossOrigin: "anonymous" as const,
}));
