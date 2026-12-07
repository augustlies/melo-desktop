import { argbFromRgb, themeFromSourceColor, QuantizerCelebi, Score } from '@material/material-color-utilities'

self.onmessage = (event: MessageEvent<{ pixels: Uint8ClampedArray }>) => {
  const { pixels } = event.data
  const colors: number[] = []
  for (let i = 0; i < pixels.length; i += 4) {
    if (pixels[i + 3] < 180) continue
    colors.push(argbFromRgb(pixels[i], pixels[i + 1], pixels[i + 2]))
  }
  const seed = Score.score(QuantizerCelebi.quantize(colors, 32))[0] ?? 0xff789080
  const theme = themeFromSourceColor(seed)
  const hex = (argb: number) => `#${(argb & 0xffffff).toString(16).padStart(6, '0')}`
  self.postMessage({ seed: hex(seed), light: hex(theme.schemes.light.primary), dark: hex(theme.schemes.dark.primary), surface: hex(theme.schemes.dark.surface), accent: hex(theme.schemes.dark.secondary) })
}
