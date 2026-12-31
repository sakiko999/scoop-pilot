import assert from 'node:assert/strict'
import test from 'node:test'
import { duration, eta, nearestPoint, plotSeries, progressLabel, rate } from '../src/lib/downloads.ts'
import type { SpeedPoint, Transfer } from '../src/lib/types.ts'

const point = (elapsed: number, speed: number): SpeedPoint => ({
  elapsed,
  speed,
  downloaded: 100,
  connections: null,
})
const transfer: Transfer = {
  id: 1,
  file: 'archive.zip',
  transport: 'curl',
  viaProxy: true,
  started: 1000,
  elapsed: 2000,
  state: 'downloading',
  progress: { downloaded: 100, total: 1000, speed: 400, connections: null },
  peak: 400,
}
test('speed units, missing reports, elapsed times and ETA distinguish zero and unknown', () => {
  assert.equal(rate(0), '0 B/s')
  assert.equal(rate(null), '—')
  assert.equal(rate(1048576), '1 MB/s')
  assert.equal(duration(59000), '00:59')
  assert.equal(duration(3605000), '1:00:05')
  assert.equal(eta(transfer, 2000), 3000)
  assert.equal(eta({ ...transfer, state: 'failed' }, 2000), null)
  assert.equal(eta(transfer, 5001), null)
  const progress = transfer.progress
  assert.ok(progress)
  for (const change of [
    { total: null },
    { total: 0 },
    { speed: 0 },
    { speed: null },
    { downloaded: 1000 },
  ]) {
    assert.equal(eta({ ...transfer, progress: { ...progress, ...change } }, 2000), null)
  }
})
test('the percentage reaches 100% only once the reported file size has arrived', () => {
  const label = (downloaded: number, total: number | null = 10000) =>
    progressLabel({ downloaded, total, speed: null, connections: null })
  assert.equal(progressLabel(null), null)
  assert.equal(label(1, null), null)
  assert.equal(label(0, 0), null)
  assert.equal(label(0), '0.0%')
  assert.equal(label(6875), '68.8%')
  assert.equal(label(9999), '99.9%')
  assert.equal(label(10000), '100%')
  assert.equal(label(10001), '100%')
})
test('download plots use elapsed times, trim to a minute, and leave gaps for missing reports', () => {
  const { start, end, top, segments, locations } = plotSeries(
    [point(999, 999999999), point(1000, 0), point(2000, 1024), point(59000, 256), point(61000, 512)],
    61000,
  )
  assert.equal(start, 1000)
  assert.equal(end, 61000)
  assert.equal(top, 1024)
  assert.equal(locations[0].y, 100)
  assert.equal(locations[1].y, 0)
  assert.equal(locations[2].y, 75)
  assert.deepEqual(
    segments.map((line) => line.length),
    [2, 2],
  )
  assert.equal(nearestPoint(locations, 10), 1)
  assert.equal(nearestPoint(locations, 93), 2)
  assert.equal(nearestPoint(locations, 100), 3)
  assert.equal(plotSeries([point(0, 12)], 61000).locations.length, 0)
})
test('a single early sample and an idle connection do not create invented points', () => {
  assert.deepEqual(plotSeries([], 0).segments, [])
  const plot = plotSeries([point(0, 0)], 0)
  assert.ok(plot.top > 0)
  assert.equal(plot.segments.length, 1)
  assert.deepEqual(plot.locations, [{ point: point(0, 0), x: 0, y: 100 }])
})
