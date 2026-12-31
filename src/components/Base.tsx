import type { LucideIcon } from 'lucide-react'
import { Check, ChevronDown, Inbox, LoaderCircle, X } from 'lucide-react'
import type { ButtonHTMLAttributes, CSSProperties, ReactNode } from 'react'
import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import { createPortal } from 'react-dom'
import { usePilot } from '../lib/context.ts'

type Btn = ButtonHTMLAttributes<HTMLButtonElement> & {
  icon?: LucideIcon
  busy?: boolean
  kind?: 'primary' | 'danger' | 'quiet' | 'normal' | 'ghost'
  selected?: boolean
}
export function Button({
  icon: Icon,
  busy,
  kind = 'normal',
  selected,
  className = '',
  children,
  disabled,
  ...rest
}: Btn) {
  return (
    <button
      type="button"
      className={`button ${kind} ${selected ? 'selected' : ''} ${className}`}
      disabled={busy || disabled}
      aria-pressed={selected}
      {...rest}
    >
      {busy ? <LoaderCircle size={16} className="spin" /> : Icon && <Icon size={16} />}
      {children}
    </button>
  )
}
export function Tool({
  label,
  icon,
  kind,
  className = '',
  ...props
}: Btn & { label: string; icon: LucideIcon }) {
  return (
    <Button
      title={label}
      aria-label={label}
      kind={kind}
      icon={icon}
      className={`tool ${className}`}
      {...props}
    />
  )
}
export function Segment({ children, label }: { children: ReactNode; label: string }) {
  return (
    <fieldset className="segment" aria-label={label}>
      {children}
    </fieldset>
  )
}
export function Popup({
  onClose,
  anchor,
  children,
  wide = false,
  trigger,
}: {
  trigger?: HTMLElement
  onClose: () => void
  anchor: { x: number; y: number; right?: boolean; top?: number }
  children: ReactNode
  wide?: boolean
}) {
  const ref = useRef<HTMLDivElement>(null)
  const [pos, setPos] = useState<CSSProperties>({ left: anchor.x, top: anchor.y, visibility: 'hidden' })
  useLayoutEffect(() => {
    const element = ref.current
    if (!element) return
    const { width, height } = element.getBoundingClientRect()
    const left = Math.max(
      8,
      Math.min(window.innerWidth - width - 8, anchor.x - (anchor.right ? width : 0)),
    )
    const above = anchor.y + height > window.innerHeight - 8
    const top = Math.max(
      8,
      Math.min(
        window.innerHeight - height - 8,
        above ? (anchor.top ?? anchor.y) - height - 5 : anchor.y,
      ),
    )
    setPos({ left, top })
  }, [anchor.x, anchor.y, anchor.right, anchor.top])
  useLayoutEffect(() => {
    if (!pos.visibility) ref.current?.focus({ preventScroll: true })
  }, [pos.visibility])
  useEffect(() => {
    const outside = (event: PointerEvent | FocusEvent) => {
      if (!ref.current?.contains(event.target as Node) && !trigger?.contains(event.target as Node))
        onClose()
    }
    const key = (e: KeyboardEvent) => {
      const popup = ref.current
      if (!popup || e.isComposing) return
      if (e.key === 'Escape') {
        e.preventDefault()
        e.stopPropagation()
        onClose()
        trigger?.focus({ preventScroll: true })
        return
      }
      if (
        !popup.contains(e.target as Node) ||
        !(e.target instanceof HTMLElement) ||
        e.target.matches('input,select,textarea,[contenteditable]')
      )
        return
      if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return
      const items = Array.from(
        popup.querySelectorAll<HTMLElement>('button:enabled,select:enabled,input:enabled'),
      )
      if (!items.length) return
      const index = items.indexOf(e.target)
      const next =
        e.key === 'ArrowDown' ? (index + 1) % items.length : index <= 0 ? items.length - 1 : index - 1
      items[next].focus()
      e.preventDefault()
      e.stopPropagation()
    }
    window.addEventListener('pointerdown', outside)
    window.addEventListener('focusin', outside)
    window.addEventListener('keydown', key, true)
    window.addEventListener('resize', onClose)
    return () => {
      window.removeEventListener('pointerdown', outside)
      window.removeEventListener('focusin', outside)
      window.removeEventListener('keydown', key, true)
      window.removeEventListener('resize', onClose)
    }
  }, [onClose, trigger])
  return createPortal(
    <div ref={ref} tabIndex={-1} className={`popup${wide ? ' wide' : ''}`} style={pos}>
      {children}
    </div>,
    document.body,
  )
}
export function Menu({
  label,
  icon,
  text,
  children,
  kind,
  wide,
  selected,
  className,
}: {
  label: string
  children: (close: () => void) => ReactNode
  kind?: Btn['kind']
  wide?: boolean
  selected?: boolean
  className?: string
} & ({ icon: LucideIcon; text?: never } | { text: ReactNode; icon?: never })) {
  const [anchor, setAnchor] = useState<DOMRect | null>(null)
  const trigger = useRef<HTMLElement | null>(null)
  const close = () => setAnchor(null)
  return (
    <>
      <Button
        icon={icon}
        kind={kind}
        aria-label={label}
        title={label}
        className={[!text && 'tool', className].filter(Boolean).join(' ')}
        selected={selected || !!anchor}
        aria-expanded={!!anchor}
        aria-haspopup="true"
        onClick={(e) => {
          trigger.current = e.currentTarget
          setAnchor(anchor ? null : e.currentTarget.getBoundingClientRect())
        }}
      >
        {text && (
          <>
            {text}
            <ChevronDown size={16} />
          </>
        )}
      </Button>
      {anchor && (
        <Popup
          trigger={trigger.current ?? undefined}
          anchor={{
            x: text ? anchor.left : anchor.right,
            y: anchor.bottom + 5,
            top: anchor.top,
            right: !text,
          }}
          onClose={close}
          wide={wide}
        >
          {children(close)}
        </Popup>
      )}
    </>
  )
}
export function MenuItem({
  icon: Icon,
  children,
  checked,
  hotkey,
  danger,
  ...props
}: Btn & { checked?: boolean; hotkey?: string; danger?: boolean }) {
  return (
    <button
      type="button"
      className={`menu-item${danger ? ' destructive' : ''}${checked ? ' checked' : ''}`}
      {...props}
    >
      {Icon && <Icon size={16} />}
      <span>{children}</span>
      {hotkey && <kbd>{hotkey}</kbd>}
      {checked && <Check size={15} />}
    </button>
  )
}
export function Empty({
  icon: Icon = Inbox,
  title,
  note,
  action,
}: {
  icon?: LucideIcon
  title: string
  note?: string
  action?: ReactNode
}) {
  return (
    <div className="empty">
      <Icon size={36} strokeWidth={1.35} />
      <h3>{title}</h3>
      {note && <p>{note}</p>}
      {action}
    </div>
  )
}
export function Modal({
  title,
  icon: Icon,
  onClose,
  children,
  actions,
  wide = false,
}: {
  title: string
  icon?: LucideIcon
  onClose: () => void
  children: ReactNode
  actions?: ReactNode
  wide?: boolean
}) {
  const ref = useRef<HTMLDialogElement>(null)
  const { t } = usePilot()
  useLayoutEffect(() => {
    const d = ref.current
    d?.showModal()
    return () => d?.close()
  }, [])
  return (
    <dialog
      aria-label={title}
      ref={ref}
      className={`modal${wide ? ' wide' : ''}`}
      onCancel={(e) => {
        e.preventDefault()
        onClose()
      }}
    >
      <div className="dialog-head">
        {Icon && <Icon size={21} />}
        <h2>{title}</h2>
        <Tool label={t('关闭', 'Close')} icon={X} kind="quiet" onClick={onClose} />
      </div>
      <div className="dialog-content">{children}</div>
      {actions && <div className="dialog-actions">{actions}</div>}
    </dialog>
  )
}
export function Select({
  value,
  onChange,
  options,
  label,
  disabled,
}: {
  value: string
  onChange: (s: string) => void
  options: [string, string][]
  label: string
  disabled?: boolean
}) {
  return (
    <div className="select">
      <select
        aria-label={label}
        value={value}
        disabled={disabled}
        onChange={(e) => onChange(e.target.value)}
      >
        {options.map(([v, l]) => (
          <option key={v} value={v}>
            {l}
          </option>
        ))}
      </select>
      <ChevronDown size={14} />
    </div>
  )
}
export function Switch({
  value,
  label,
  onChange,
  disabled,
}: {
  value: boolean
  label: string
  onChange: (v: boolean) => void
  disabled?: boolean
}) {
  return (
    <button
      aria-label={label}
      className="switch"
      role="switch"
      aria-checked={value}
      type="button"
      disabled={disabled}
      onClick={() => onChange(!value)}
    >
      <span />
    </button>
  )
}
export function CheckBox({
  checked,
  mixed,
  label,
  toggle,
  disabled,
}: {
  checked: boolean
  mixed?: boolean
  label: string
  toggle: () => void
  disabled?: boolean
}) {
  return (
    <input
      ref={(input) => {
        if (input) input.indeterminate = !!mixed
      }}
      className="check"
      type="checkbox"
      checked={checked}
      aria-label={label}
      disabled={disabled}
      onChange={toggle}
      onClick={(e) => e.stopPropagation()}
    />
  )
}
