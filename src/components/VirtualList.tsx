import type { KeyboardEvent, ReactNode } from 'react'
import { useLayoutEffect, useRef, useState } from 'react'

export function VirtualList<T>({
  items,
  height,
  render,
  rowKey,
  reset,
  focusIndex = -1,
  onKeyDown,
  label,
}: {
  items: T[]
  height: number
  render: (item: T, index: number) => ReactNode
  rowKey: (item: T) => string
  reset: string
  focusIndex?: number
  onKeyDown?: (e: KeyboardEvent<HTMLElement>) => void
  label: string
}) {
  const ref = useRef<HTMLElement>(null)
  const [top, setTop] = useState(0)
  const [size, setSize] = useState(600)
  const initial = useRef(reset)
  useLayoutEffect(() => {
    const el = ref.current
    if (!el) return
    const measure = () => setSize(el.clientHeight)
    const observer = new ResizeObserver(measure)
    measure()
    observer.observe(el)
    return () => observer.disconnect()
  }, [])
  useLayoutEffect(() => {
    if (ref.current && initial.current !== reset) {
      initial.current = reset
      ref.current.scrollTop = 0
      setTop(0)
    }
  }, [reset])
  useLayoutEffect(() => {
    const el = ref.current
    if (focusIndex < 0 || !el) return
    const start = focusIndex * height
    const end = start + height
    if (start < el.scrollTop) el.scrollTop = start
    else if (end > el.scrollTop + el.clientHeight) el.scrollTop = end - el.clientHeight
    setTop(el.scrollTop)
  }, [focusIndex, height])
  const first = Math.max(0, Math.min(items.length, Math.floor(top / height)) - 7)
  const last = Math.min(items.length, Math.ceil((top + size) / height) + 7)
  return (
    <section
      ref={ref}
      className="virtual-list"
      aria-label={label}
      // biome-ignore lint/a11y/noNoninteractiveTabindex: a virtualized scroll region needs a persistent keyboard focus target
      tabIndex={0}
      onKeyDown={onKeyDown}
      onScroll={(e) => setTop(e.currentTarget.scrollTop)}
    >
      <div style={{ height: items.length * height, position: 'relative' }}>
        <div style={{ transform: `translateY(${first * height}px)` }}>
          {items.slice(first, last).map((item, i) => (
            <div style={{ height }} key={rowKey(item)}>
              {render(item, first + i)}
            </div>
          ))}
        </div>
      </div>
    </section>
  )
}
