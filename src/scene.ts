/** An original, deterministic still for the local sample. No network or playback. */
export function drawScene(canvas: HTMLCanvasElement, progress: number, variant: number = 0): void {
  const W = 1440,
    H = 810,
    lake = 446
  canvas.width = W
  canvas.height = H
  const c = canvas.getContext('2d')!
  type XY = [number, number]
  type Ink = string | CanvasGradient
  const clamp = (v: number) => Math.min(1, Math.max(0, v))
  const t = clamp(progress)
  let seed = (48328 + variant * 621) >>> 0
  const rnd = () => (seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0) / 4294967296
  const jitter = () => 2 * rnd() - 1
  const lerp = (a: number, b: number, p: number) => a + (b - a) * p
  const mix = (a: string, b: string, p: number) => {
    const x = parseInt(a.slice(1), 16),
      y = parseInt(b.slice(1), 16)
    const channel = (i: number) => Math.round(lerp((x >> i) & 255, (y >> i) & 255, clamp(p)))
    return '#' + (0x1000000 + channel(16) * 65536 + channel(8) * 256 + channel(0)).toString(16).slice(1)
  }
  const night = clamp((t - 0.7) / 0.25) ** 1.25
  const warm = clamp((t - 0.22) / 0.36)
  const day = Math.sin(clamp(t / 0.88) * Math.PI)
  const color = (early: string, late: string, dark: string) => mix(mix(early, late, warm), dark, night)
  const gradient = (top: number, bottom: number, ...colors: string[]) => {
    const g = c.createLinearGradient(0, top, 0, bottom)
    colors.forEach((col, i) => g.addColorStop(i / (colors.length - 1), col))
    return g
  }
  const box = (x: number, y: number, w: number, h: number, ink: Ink) => {
    c.fillStyle = ink
    c.fillRect(x, y, w, h)
  }
  const shape = (ink: Ink, points: XY[]) => {
    c.beginPath()
    for (const [x, y] of points) c.lineTo(x, y)
    c.closePath()
    c.fillStyle = ink
    c.fill()
  }
  const oval = (x: number, y: number, rx: number, ry: number, ink: Ink) => {
    c.fillStyle = ink
    c.beginPath()
    c.ellipse(x, y, rx, ry, 0, 0, 2 * Math.PI)
    c.fill()
  }
  const glow = (x: number, y: number, rx: number, ry: number, ink: string) => {
    c.save()
    c.translate(x, y)
    c.scale(rx, ry)
    const g = c.createRadialGradient(0, 0, 0, 0, 0, 1)
    g.addColorStop(0, ink)
    g.addColorStop(1, ink.slice(0, 7) + '00')
    box(-1, -1, 2, 2, g)
    c.restore()
  }
  // Midpoint displacement keeps both the large silhouettes and fine rock edges irregular.
  const rough = (keys: XY[], grain: number, step = 3): XY[] => {
    const out: XY[] = []
    const split = (a: XY, b: XY) => {
      const dx = b[0] - a[0]
      if (dx < step) {
        out.push(a)
        return
      }
      const mid: XY = [a[0] + dx / 2, (a[1] + b[1]) / 2 + jitter() * grain * dx ** 0.73]
      split(a, mid)
      split(mid, b)
    }
    for (let i = 1; i < keys.length; ++i) split(keys[i - 1]!, keys[i]!)
    out.push(keys[keys.length - 1]!)
    return out
  }
  const pan = (t - 0.62) * 245 + (variant === 1 ? 102 : variant === 2 ? -116 : 0)
  if (variant === 1) {
    c.translate(W, 0)
    c.scale(-1, 1)
  }
  const sx = 895 + (t - 0.62) * 670 + (variant === 2 ? -100 : 0)
  const sy = 326 - day * 197 + t * 138
  const gold = color('#fff7db', '#ffca75', '#9cbbf8')
  const haze = color('#efded1', '#ffc098', '#596198')
  const sky = color('#5689aa', '#826d91', '#101831')
  box(
    0,
    0,
    W,
    lake + 5,
    gradient(
      0,
      lake,
      sky,
      color('#a1c5cf', '#e99392', '#263768'),
      color('#ffedcc', '#ffbc82', '#545887'),
      haze,
    ),
  )
  glow(sx, sy, 725, 400, color('#fffbd6', '#ffbc74', '#6386dc') + 'ae')
  glow(sx, sy, 329, 240, color('#fffbe5', '#ffdb7c', '#818fe1') + 'd2')
  glow(sx, sy, 126, 126, '#fff291c0')
  oval(sx, sy, 47, 47, '#ffffde')
  if (night > 0) {
    c.globalAlpha = night
    glow(785, 112, 120, 120, '#94cae744')
    oval(785, 112, 24, 24, '#ffe9c4')
    oval(776, 105, 22, 22, '#293e6c')
    c.globalAlpha = 1
  }
  for (let i = 0; i < 290; i++) {
    c.globalAlpha = night * rnd()
    oval(rnd() * W, rnd() * 330, 0.4 + rnd(), 0.8, '#fffcdb')
  }
  // Long wind-sheared cloud banks, painted in narrow overlapping ribbons.
  for (let i = 0; i < 28; i++) {
    const x = ((rnd() * 1750 + t * 175) % 1750) - 220,
      y = 23 + rnd() * 255,
      w = 60 + rnd() * 290
    const cloud =
      i % 3 === 1 ? color('#ffeedc', '#ffdfac', '#846e9a') : color('#ffffff', '#ffb3a2', '#3c4979')
    for (let k = 0; k < 9; k++) {
      const u = x + jitter() * w * 0.4,
        v = y + jitter() * 8
      const l = w * (0.25 + rnd() * 0.8),
        h = 1 + rnd() * 7
      c.globalAlpha = (0.04 + rnd() * 0.2) * (1 - 0.55 * night)
      const top = rough(
        [
          [u - l / 2, v],
          [u, v - h],
          [u + l / 2, v - 3],
        ],
        0.125,
        7,
      )
      shape(cloud, [...top, [u - l * 0.05, v + h * 0.3]])
    }
  }
  c.globalAlpha = 1
  const hill = (keys: XY[], ink: Ink, grain: number, base = lake) => {
    const ridge = rough(keys, grain)
    shape(ink, [...ridge, [ridge[ridge.length - 1]![0], base], [ridge[0]![0], base]])
    return ridge
  }
  hill(
    [
      [-10, 205],
      [370, 260],
      [570, 187],
      [648, 273],
      [742, 235],
      [860, 337],
      [998, 297],
      [1120, 230],
      [1450, 190],
    ],
    gradient(160, lake, color('#8fa8be', '#b97786', '#394678'), haze),
    1.22,
  )
  hill(
    [
      [-10, 280],
      [298, 227],
      [633, 333],
      [760, 303],
      [862, 362],
      [1077, 275],
      [1450, 300],
    ],
    gradient(205, lake, color('#718da0', '#986279', '#26365e'), haze),
    0.97,
  )

  // Draw folded ridges as broken planes. Snow follows the crest and runs
  // down the gullies, with a warm face and a blue face on each fold.
  function massif(keys: XY[], left: boolean, snowLine: number) {
    const rock = color('#425e77', '#50476a', '#172e52')
    const rockLit = color('#8095a1', '#b87175', '#445178')
    const snow = color('#e9f5f2', '#ffdfbd', '#a8bdeb')
    const snowBlue = color('#9bb7c8', '#aa97b1', '#576ea1')
    const crest = rough(
      keys.map(([x, y]) => [x - pan, y]),
      1.04,
      5,
    )
    const foot = lake + 3
    shape(rock, [...crest, [crest[crest.length - 1]![0], foot], [crest[0]![0], foot]])
    c.save()
    c.clip()
    for (let i = 0; i < crest.length - 1; i++) {
      const [x, y] = crest[i]!,
        [x2, y2] = crest[i + 1]!
      const a = crest[Math.max(0, i - 5)]!,
        b = crest[Math.min(crest.length - 1, i + 5)]!
      const slope = (b[1] - a[1]) / (b[0] - a[0])
      const l = clamp(
        0.32 + (left ? 1 : -1) * (0.5 * slope + (0.17 * (y2 - y)) / (x2 - x)) + jitter() * 0.17,
      )
      const dir = (left ? -0.4 : 0.4) + Math.sin(x * 0.043) * 0.34 + jitter() * 0.25
      const fold = (u: number, v: number, d: number, w: number): XY[] => {
        const pts: XY[] = [[u, v]]
        for (let j = 1; j <= 5; j++) {
          const z = j / 5
          pts.push([u + dir * z * d + jitter() * w * z, v + z * d])
        }
        return pts
      }
      const depth = foot - y
      const face = mix(rock, rockLit, l * 0.86 + rnd() * 0.13)
      shape(face, [...fold(x, y, depth, 21), ...fold(x2 + 3, y2, depth, 26).reverse()])
      const ice = Math.min(164, Math.max(0, (snowLine - y) * (0.11 + 0.81 * rnd()) + jitter() * 26))
      if (ice > 0) {
        const tint = mix(snowBlue, snow, clamp(l * 1.28 - 0.1))
        shape(tint, [...fold(x, y, ice, 8), ...fold(x2 + 1, y2, ice * (0.3 + rnd() * 0.5), 6).reverse()])
        for (let k = 0; k < 4; k++) {
          const d = rnd() * ice,
            px = x + dir * d + jitter() * 8,
            py = y + d
          const q = 5 + rnd() * 34
          shape(k % 2 ? face : tint, [
            [px, py],
            [px + 1 + rnd() * 5, py - 2],
            [px + q * dir + jitter() * 9, py + q],
          ])
        }
      }
    }
    // Small ledges interrupt the long shadows as they cross the snow line.
    const saved = seed
    for (const [x, y] of crest) {
      for (let j = 0; j < 13; j++) {
        const h = rnd() * 190,
          u = x + jitter() * h * 0.7,
          v = y + h
        const w = 2 + rnd() ** 2 * 21,
          dx = left ? -w : w
        const light = v < snowLine + rnd() * 25
        const ink = rnd() > 0.54 ? (light ? snow : rockLit) : rock
        c.globalAlpha = 0.08 + rnd() * 0.36
        shape(ink, [
          [u, v],
          [u + dx * 0.5, v + w * 0.42],
          [u + dx, v + 1.46 * w],
          [u + dx * 0.4, v + w],
        ])
      }
    }
    seed = saved
    c.globalAlpha = 1
    box(0, 64, W, foot - 64, gradient(64, foot, rock + '00', rock + '0d', haze + 'bc'))
    c.restore()
  }
  massif(
    [
      [-360, 192],
      [30, 242],
      [115, 191],
      [199, 232],
      [245, 194],
      [278, 201],
      [357, 128],
      [401, 79],
      [427, 143],
      [462, 157],
      [506, 224],
      [542, 198],
      [626, 280],
      [690, 312],
      [769, 376],
      [986, 453],
    ],
    true,
    241,
  )
  massif(
    [
      [758, 450],
      [934, 353],
      [1018, 315],
      [1074, 235],
      [1120, 253],
      [1200, 163],
      [1221, 189],
      [1240, 195],
      [1280, 245],
      [1372, 181],
      [1493, 193],
      [1830, 234],
    ],
    false,
    260,
  )
  glow(sx, 375, 432, 220, gold + '81')
  for (let i = 0; i < 7; i++) {
    glow(130 + rnd() * 1200, 370 + rnd() * 69, 310, 7 + rnd() * 20, haze + '59')
  }
  const pine = color('#0a3440', '#0c3040', '#07142c')
  const bank = color('#4a7782', '#4c526d', '#1d3050')
  hill(
    [
      [-10, 252],
      [255, 327],
      [405, 305],
      [761, 408],
      [932, 447],
    ],
    gradient(270, lake, bank, haze + '8e'),
    0.59,
  )
  hill(
    [
      [803, 446],
      [1050, 383],
      [1215, 318],
      [1450, 242],
    ],
    gradient(255, lake, bank, haze + '91'),
    0.57,
  )
  function strand(x0: number, x1: number, rise: number, ink: string, level: number) {
    const left = x0 < x1
    const xy: XY[] = []
    for (let j = 0; j <= 10; j++) {
      const u = j / 10
      xy.push([lerp(x0, x1, u), level - rise * (1 - u) ** 1.4 * (1 + 0.18 * jitter())])
    }
    const line = hill(left ? xy : xy.reverse(), ink, 0.19, level)
    for (const [x, y] of line) {
      const h = (1 + Math.abs(x - x1) / 36) * rnd() + 1
      shape(ink, [
        [x - h * 0.23, y + 2],
        [x, y - h],
        [x + h * 0.23, y + 2],
      ])
    }
  }
  strand(-4, 824, 104, bank, lake)
  strand(W + 4, 928, 90, bank, lake)
  strand(-4, 584, 90, mix(bank, pine, 0.53), lake)
  strand(W + 4, 1098, 67, mix(bank, pine, 0.52), lake)

  // Reflect the completed landscape in horizontal strips, increasingly
  // distorted near the viewer. The strip source never overlaps its target.
  c.save()
  c.setTransform(1, 0, 0, -1, 0, 2 * lake)
  for (let d = 0; d < H - lake; d += 2) {
    const offset = jitter() * (0.8 + d * 0.056)
    c.drawImage(canvas, 0, lake - d - 2, W, 2, -22 + offset, lake - d - 2, W + 44, 2)
  }
  c.restore()
  const water = color('#14697b', '#176576', '#0e3053')
  box(0, lake, W, H - lake, gradient(lake, H, water + '4d', water + 'ae', pine + 'ed'))
  const shine = lerp(sx, 785, night)
  glow(shine, lake + 6, 548, 316, gold + '74')
  glow(shine, lake + 104, 100, 253, gold + '6c')
  for (let i = 0; i < 3700; i++) {
    const d = rnd() ** 1.65,
      x = rnd() * W,
      y = lake + d * (H - lake)
    const w = (3 + 23 * rnd()) * (0.53 + 2 * d)
    const light = Math.abs(x - shine) < (64 + d * 257) * rnd()
    c.globalAlpha = (0.03 + rnd() * 0.35) * (light ? 1 : 0.65)
    oval(x, y, w, 0.25 + d * rnd() * 1.7, light ? gold : i % 2 ? pine : '#92d8d1')
  }
  for (let i = 0; i < 610; i++) {
    const d = rnd() ** 1.5
    const x = shine + jitter() * rnd() * (40 + d * 145)
    c.globalAlpha = (0.23 + 0.76 * rnd()) * (1 - 0.68 * d) * (1 - night * 0.62)
    oval(x, lake + d * 322, 1 + 16 * rnd(), 0.5 + 1.3 * d, night > 0.7 ? '#dcebff' : '#fff5ba')
  }
  c.globalAlpha = 1
  strand(-12, 457, 89, mix(pine, bank, 0.21), 485)
  strand(W + 5, 1093, 79, mix(pine, bank, 0.28), 478)

  // One solitary canoeist and the widening wake.
  const boat = 855 + (t - 0.62) * 751,
    by = 590 + 31 * Math.sin(6 * t)
  c.save()
  c.translate(boat, by)
  const cut = '#102437'
  for (let i = 0; i < 25; i++) {
    oval(jitter() * 48 - i * 1.8, i * 1.25, 12 + rnd() * 30, 0.8, i % 2 ? '#ffdfa186' : '#172d4194')
  }
  shape(cut, [
    [-73, -16],
    [-46, -9],
    [34, -9],
    [73, -19],
    [55, -4],
    [41, 0],
    [-51, 1],
    [-64, -4],
  ])
  shape('#d65936', [
    [-70, -14],
    [-45, -8],
    [39, -8],
    [69, -17],
    [52, -7],
    [14, -4],
    [-52, -5],
  ])
  shape(cut, [
    [-12, -10],
    [-9, -32],
    [-3, -38],
    [5, -33],
    [10, -9],
  ])
  shape('#e77c37', [
    [-8, -31],
    [-4, -34],
    [3, -31],
    [6, -18],
    [-10, -19],
  ])
  oval(-1, -40, 5.7, 6.5, cut)
  oval(0, -42, 10, 1.7, cut)
  shape(cut, [
    [0, -26],
    [16, -24],
    [17, -27],
    [2, -32],
  ])
  shape(cut, [
    [8, -37],
    [10, -37],
    [39, 5],
    [36, 6],
  ])
  shape(cut, [
    [30, -5],
    [35, -4],
    [44, 8],
    [37, 9],
  ])
  c.restore()

  // Pine boughs are staggered, swept down and divided into needle clusters.
  function fir(x: number, y: number, h: number, ink: string) {
    const lean = jitter() * 0.048 * h,
      width = h * (0.145 + rnd() * 0.099)
    shape(ink, [
      [x - 0.017 * h, y],
      [x + lean, y - h],
      [x + 0.017 * h, y],
    ])
    const count = h > 160 ? 64 : h > 60 ? 35 : 18
    const tips = h > 100 ? 10 : 4
    for (let i = 0; i < count; i++) {
      const f = 0.03 + (i * 0.89) / count,
        side = i % 2 ? 1 : -1
      const u = x + lean * (1 - f),
        v = y - h + h * f
      const w = width * (0.15 + f) * (0.45 + rnd() * 0.73) * side
      const dy = h * (0.012 + rnd() * 0.095) * (0.4 + f)
      const branch: XY[] = [
        [u, v],
        [u + w * 0.36, v + dy * 0.33],
        [u + w * 0.68, v + dy * 0.95],
        [u + w, v + dy],
      ]
      for (let j = tips; j >= 0; j--) {
        const p = j / (tips + 1)
        const a = u + w * p,
          b = v + dy * p
        branch.push(
          [a + w * 0.07, b + rnd() * h * 0.026],
          [a + w * (0.11 + rnd() * 0.15), b + h * (0.018 + rnd() * 0.061)],
        )
      }
      shape(ink, branch)
    }
  }
  for (let i = 0; i < 2; i++) {
    const offset = i === 0 ? -pan * 0.35 : pan * 0.25
    const p = (x: number) => (i === 0 ? x : W - x)
    const dark = mix(pine, '#030f1e', 0.45)
    const land: XY[] = [
      [p(-100), 492],
      [p(92), 637],
      [p(215), 692],
      [p(277), 747],
      [p(472 + offset), 798],
      [p(500 + offset), H],
    ]
    for (let j = 0; j < 35; j++) {
      const x = rnd() * 382
      fir(p(x), 635 + x * 0.46, (42 + rnd() * 194) * (1 - x / 402), mix(dark, bank, 0.18))
    }
    hill(i ? land.reverse() : land, dark, 0.38, H)
    fir(p(50), 660, i === 0 ? 490 : 400, dark)
    fir(p(137), 691, i === 0 ? 296 : 234, dark)
    fir(p(203), 709, i === 0 ? 160 : 196, dark)
    fir(p(298), 782, 117, dark)
    for (let j = 0; j < 22; j++) {
      const x = rnd() * 421
      fir(p(x), 817, (62 + rnd() * 194) * (1 - x / 480), mix(dark, '#051424', 0.54))
    }
  }
  // A loose V of swifts gives scale to the valley.
  for (let i = 0; i < 7; i++) {
    const x = 645 + 30 * i + (t - 0.62) * 314
    const y = 139 + 14 * Math.abs(i - 3) + jitter() * 13 + (t - 0.62) * 106
    const s = 5 + rnd() * 8
    c.strokeStyle = '#503d52'
    c.lineWidth = 1.7
    c.beginPath()
    c.moveTo(x - s, y - s * 0.38)
    c.quadraticCurveTo(x - s * 0.28, y - s * 0.42, x, y + s * 0.12)
    c.quadraticCurveTo(x + s * 0.26, y - s * 0.43, x + s, y - s * 0.64)
    c.stroke()
  }
  c.resetTransform()
  const vignette = c.createRadialGradient(W * 0.52, H * 0.4, 265, W * 0.52, H * 0.4, 884)
  vignette.addColorStop(0, '#05162a00')
  vignette.addColorStop(1, '#03152866')
  box(0, 0, W, H, vignette)
  const pixels = c.getImageData(0, 0, W, H)
  const data = pixels.data
  for (let i = 0; i < data.length; i += 4) {
    const noise = jitter() * 4.6
    data[i] = data[i]! + noise
    data[i + 1] = data[i + 1]! + noise
    data[i + 2] = data[i + 2]! + noise
  }
  c.putImageData(pixels, 0, 0)
}
