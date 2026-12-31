import { bytes } from './catalog.ts'
import type { SpeedPoint, Transfer, Translate } from './types.ts'

export function transferStatus(state: Transfer['state'], t: Translate) {
  return {
    downloading: t('下载中', 'Downloading'),
    verifying: t('校验中', 'Verifying'),
    verified: t('已校验', 'Verified'),
    failed: t('失败', 'Failed'),
    cancelled: t('已取消', 'Cancelled'),
  }[state]
}

export function rate(speed?: number | null) {
  return speed == null ? '—' : `${bytes(speed)}/s`
}

export function progressLabel(p: Transfer['progress']) {
  if (!p?.total) return null
  if (p.downloaded >= p.total) return '100%'
  // Rounding the final fraction up would announce completion before the last byte.
  return `${Math.min(99.9, (100 * p.downloaded) / p.total).toFixed(1)}%`
}

export function duration(ms: number) {
  const seconds = Math.floor(ms / 1000)
  const pad = (v: number) => String(v).padStart(2, '0')
  return [
    ...(seconds >= 3600 ? [String(Math.floor(seconds / 3600))] : []),
    pad(Math.floor(seconds / 60) % 60),
    pad(seconds % 60),
  ].join(':')
}

export function eta(transfer: Transfer, elapsed: number) {
  const p = transfer.progress
  if (
    transfer.state !== 'downloading' ||
    !p?.total ||
    !p.speed ||
    p.downloaded >= p.total ||
    elapsed - transfer.elapsed > 3000
  )
    return null
  return Math.ceil((p.total - p.downloaded) / p.speed) * 1000
}

// Leave a gap when a downloader stops reporting. Connecting two far-apart
// readings with a straight line would imply continuous measurements.
const GAP_MS = 3000
export function plotSeries(samples: SpeedPoint[], elapsed: number) {
  const end = Math.max(1, elapsed, samples.at(-1)?.elapsed ?? 0)
  const start = Math.max(0, end - 60000)
  const points = samples.filter(({ elapsed }) => elapsed >= start)
  const peak = Math.max(4, ...points.map(({ speed }) => speed))
  const unit = 1024 ** Math.min(5, Math.floor(Math.log(peak) / Math.log(1024)))
  const order = 10 ** Math.floor(Math.log10(peak / unit))
  const top =
    ([1, 1.25, 1.5, 2, 2.5, 3, 4, 5, 6, 8, 10].find((step) => step * order * unit >= peak) ?? 10) *
    order *
    unit
  const locations = points.map((point) => ({
    point,
    x: ((point.elapsed - start) / (end - start)) * 100,
    y: 100 - (point.speed / top) * 100,
  }))
  const segments: (typeof locations)[] = []
  for (const location of locations) {
    const previous = segments.at(-1)
    if (previous && location.point.elapsed - previous[previous.length - 1].point.elapsed <= GAP_MS)
      previous.push(location)
    else segments.push([location])
  }
  return { start, end, top, locations, segments }
}

export function nearestPoint(points: { x: number }[], x: number) {
  let index = 0
  for (let i = 1; i < points.length; i++) {
    if (Math.abs(points[i].x - x) < Math.abs(points[index].x - x)) index = i
  }
  return index
}
