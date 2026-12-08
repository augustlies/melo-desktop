/**
 * Melo liquid-glass lens.
 *
 * A glass surface is modelled as a slab whose rim is a convex "squircle" bevel.
 * Light passing through the bevel is bent towards the slab's interior, so the
 * backdrop near the edges appears pulled inwards and slightly magnified, while
 * the flat centre stays undistorted and readable. The bevel's slope at every
 * pixel is encoded into an RGB displacement map (R = x, G = y, 0.5 = rest) and
 * fed to an SVG <feDisplacementMap>, which Chromium (WebView2 on Windows) can
 * apply through `backdrop-filter: url(#lens)`. Three slightly different
 * refraction strengths, one per colour channel, give a faint chromatic fringe.
 *
 * Engines without SVG backdrop filters (WebKitGTK, jsdom) never build a map:
 * the same surfaces fall back to blur + saturation in CSS.
 */

export type LensOptions = {
  /** Bevel width in CSS px; clamped to half of the smaller side. */
  bezel: number
  /** Peak refraction in CSS px at the steepest part of the bevel. */
  strength: number
  /** Chromatic aberration: relative spread between R/G/B refraction. 0 = off. */
  dispersion: number
}

const SVG_NS = 'http://www.w3.org/2000/svg'
const mapCache = new Map<string, string>()
let defs: SVGDefsElement | null = null
let counter = 0

/** True only on engines that render SVG filters inside backdrop-filter. */
export function lensSupported(): boolean {
  if (typeof window === 'undefined' || typeof navigator === 'undefined') return false
  const ua = navigator.userAgent
  if (/jsdom/i.test(ua) || /Firefox\//.test(ua)) return false
  // WebKit (Safari, WebKitGTK) accepts the syntax but ignores the url() lens.
  if (!/Chrome\/|Chromium\/|Edg\//.test(ua)) return false
  return typeof CSS !== 'undefined' && CSS.supports('backdrop-filter', 'url(#a)')
}

/** Rounded-rectangle signed distance (negative inside), plus outward normal. */
function edge(x: number, y: number, w: number, h: number, r: number) {
  const hx = w / 2, hy = h / 2
  const px = x - hx, py = y - hy
  const qx = Math.abs(px) - (hx - r), qy = Math.abs(py) - (hy - r)
  let dist: number, nx: number, ny: number
  if (qx > 0 && qy > 0) {
    const len = Math.hypot(qx, qy)
    dist = len - r; nx = qx / len; ny = qy / len
  } else if (qx > qy) {
    dist = qx - r; nx = 1; ny = 0
  } else {
    dist = qy - r; nx = 0; ny = 1
  }
  return { dist, nx: nx * Math.sign(px || 1), ny: ny * Math.sign(py || 1) }
}

/** Squircle bevel height h(t), t = 0 at the rim, 1 at the flat top. */
const height = (t: number) => Math.pow(1 - Math.pow(1 - t, 4), 1 / 4)
/** Normalised slope: steep at the rim, zero where the bevel meets the top. */
function slope(t: number) {
  const e = 1e-3
  const a = Math.max(0, t - e), b = Math.min(1, t + e)
  return (height(b) - height(a)) / (b - a)
}

/** Builds (and caches) a displacement map PNG for one surface geometry. */
export function displacementMap(w: number, h: number, radius: number, bezel: number): string | null {
  const key = `${w}x${h}r${radius}b${bezel}`
  const cached = mapCache.get(key)
  if (cached) return cached
  const canvas = document.createElement('canvas')
  canvas.width = w; canvas.height = h
  const ctx = canvas.getContext('2d')
  if (!ctx) return null
  const image = ctx.createImageData(w, h)
  const data = image.data
  // Peak slope normalises magnitudes into [-1, 1] before encoding.
  let peak = 0
  for (let i = 0; i <= 50; i++) peak = Math.max(peak, slope(i / 50))
  const r = Math.min(radius, w / 2, h / 2)
  for (let y = 0; y < h; y++) {
    for (let x = 0; x < w; x++) {
      const o = (y * w + x) * 4
      const { dist, nx, ny } = edge(x + .5, y + .5, w, h, r)
      const inset = -dist
      let dx = 0, dy = 0
      if (inset >= 0 && inset < bezel) {
        const t = inset / bezel
        const magnitude = slope(t) / peak
        // Sample from further inside: the bevel bends light towards the centre.
        dx = -nx * magnitude; dy = -ny * magnitude
      }
      data[o] = Math.round(127.5 + dx * 127.5)
      data[o + 1] = Math.round(127.5 + dy * 127.5)
      data[o + 2] = 128
      data[o + 3] = 255
    }
  }
  ctx.putImageData(image, 0, 0)
  const url = canvas.toDataURL('image/png')
  if (mapCache.size > 48) mapCache.delete(mapCache.keys().next().value as string)
  mapCache.set(key, url)
  return url
}

function definitions(): SVGDefsElement {
  if (defs && defs.isConnected) return defs
  const svg = document.createElementNS(SVG_NS, 'svg')
  svg.setAttribute('aria-hidden', 'true')
  svg.setAttribute('width', '0'); svg.setAttribute('height', '0')
  svg.setAttribute('style', 'position:absolute;width:0;height:0;overflow:hidden;pointer-events:none')
  svg.dataset.meloLens = ''
  defs = document.createElementNS(SVG_NS, 'defs')
  svg.appendChild(defs)
  document.body.appendChild(svg)
  return defs
}

function node(tag: string, attrs: Record<string, string | number>) {
  const el = document.createElementNS(SVG_NS, tag)
  for (const [k, v] of Object.entries(attrs)) el.setAttribute(k, String(v))
  return el
}

/** One live lens filter. `update` rebuilds it for a new size; `dispose` removes it. */
export function createLens() {
  const id = `melo-lens-${++counter}`
  let filter: SVGFilterElement | null = null
  return {
    id,
    update(w: number, h: number, radius: number, options: LensOptions): boolean {
      if (w < 4 || h < 4) return false
      const bezel = Math.max(2, Math.min(options.bezel, w / 2, h / 2))
      const map = displacementMap(w, h, Math.round(radius), Math.round(bezel))
      if (!map) return false
      const next = node('filter', { id, x: 0, y: 0, width: w, height: h, filterUnits: 'userSpaceOnUse', 'color-interpolation-filters': 'sRGB' }) as SVGFilterElement
      next.appendChild(node('feImage', { href: map, x: 0, y: 0, width: w, height: h, preserveAspectRatio: 'none', result: 'map' }))
      const s = options.strength
      if (options.dispersion > 0) {
        const spread = options.dispersion
        const channels: [string, number, string][] = [
          ['r', s * (1 + spread), '1 0 0 0 0  0 0 0 0 0  0 0 0 0 0  0 0 0 1 0'],
          ['g', s, '0 0 0 0 0  0 1 0 0 0  0 0 0 0 0  0 0 0 1 0'],
          ['b', s * (1 - spread), '0 0 0 0 0  0 0 0 0 0  0 0 1 0 0  0 0 0 1 0'],
        ]
        for (const [c, scale, matrix] of channels) {
          next.appendChild(node('feDisplacementMap', { in: 'SourceGraphic', in2: 'map', scale, xChannelSelector: 'R', yChannelSelector: 'G', result: `d${c}` }))
          next.appendChild(node('feColorMatrix', { in: `d${c}`, type: 'matrix', values: matrix, result: c }))
        }
        next.appendChild(node('feComposite', { in: 'r', in2: 'g', operator: 'arithmetic', k1: 0, k2: 1, k3: 1, k4: 0, result: 'rg' }))
        next.appendChild(node('feComposite', { in: 'rg', in2: 'b', operator: 'arithmetic', k1: 0, k2: 1, k3: 1, k4: 0 }))
      } else {
        next.appendChild(node('feDisplacementMap', { in: 'SourceGraphic', in2: 'map', scale: s, xChannelSelector: 'R', yChannelSelector: 'G' }))
      }
      const host = definitions()
      if (filter && filter.isConnected) host.replaceChild(next, filter)
      else host.appendChild(next)
      filter = next
      return true
    },
    dispose() { filter?.remove(); filter = null },
  }
}
