import type { KeyboardEvent, ReactNode } from 'react'
import { Link } from 'react-router-dom'

import { cn } from '../../lib/cn'

export interface TabItem<T extends string = string> {
  id: T
  label: ReactNode
  count?: number
  disabled?: boolean
}

export interface TabsProps<T extends string = string> {
  items: Array<TabItem<T>>
  value: T
  onChange: (value: T) => void
  variant?: 'underline' | 'pills' | 'segment'
  /** Segment track styling: panel (surface box) or control (compact control). */
  segmentAppearance?: 'panel' | 'control'
  size?: 'sm' | 'md'
  ariaLabel?: string
  className?: string
  fullWidth?: boolean
}

/** Accessible tab strip (roving focus with Arrow/Home/End keys). */
export function Tabs<T extends string = string>({
  items,
  value,
  onChange,
  variant = 'underline',
  segmentAppearance = 'panel',
  size = 'md',
  ariaLabel,
  className,
  fullWidth = false,
}: TabsProps<T>) {
  const enabled = items.filter((item) => !item.disabled)
  const currentIndex = enabled.findIndex((item) => item.id === value)

  const selectAndFocus = (root: HTMLElement, next: TabItem<T> | undefined) => {
    if (!next) {
      return
    }
    onChange(next.id)
    const node = root.querySelector<HTMLButtonElement>(`[data-tab="${next.id}"]`)
    node?.focus()
  }

  const handleKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (enabled.length === 0) {
      return
    }
    if (
      event.key !== 'ArrowRight' &&
      event.key !== 'ArrowLeft' &&
      event.key !== 'Home' &&
      event.key !== 'End'
    ) {
      return
    }
    event.preventDefault()
    const base = currentIndex < 0 ? 0 : currentIndex
    let nextIndex = base
    if (event.key === 'ArrowRight') {
      nextIndex = (base + 1) % enabled.length
    } else if (event.key === 'ArrowLeft') {
      nextIndex = (base - 1 + enabled.length) % enabled.length
    } else if (event.key === 'Home') {
      nextIndex = 0
    } else if (event.key === 'End') {
      nextIndex = enabled.length - 1
    }
    selectAndFocus(event.currentTarget, enabled[nextIndex])
  }

  return (
    <div
      role="tablist"
      aria-label={ariaLabel}
      onKeyDown={handleKeyDown}
      className={cn(
        'flex min-w-0 max-w-full items-center gap-1 overflow-x-auto scrollbar-none',
        variant === 'underline' && 'border-b border-line',
        variant === 'pills' && 'p-0.5',
        variant === 'segment' &&
          (segmentAppearance === 'control'
            ? 'rounded-control border border-line bg-bg/60 p-0.5'
            : 'rounded-panel border border-line bg-surface/70 p-1'),
        fullWidth && 'w-full',
        className,
      )}
    >
      {items.map((item) => {
        const selected = item.id === value
        const base = cn(
          'inline-flex shrink-0 items-center justify-center gap-1.5 font-display font-semibold whitespace-nowrap transition-colors disabled:pointer-events-none disabled:opacity-40',
          size === 'sm' ? 'h-8 px-2.5 text-xs' : 'h-9 px-3 text-body-lg',
          fullWidth && 'flex-1',
        )
        const style =
          variant === 'underline'
            ? cn(
                '-mb-px rounded-t-control border-b-2',
                selected
                  ? 'border-lavender text-text'
                  : 'border-transparent text-text3 hover:text-text2',
              )
            : variant === 'pills'
              ? cn(
                  'rounded-full border',
                  selected ? 'control-active' : 'border-transparent text-text3 hover:bg-white/5 hover:text-text',
                )
              : cn(
                  'rounded-control',
                  selected ? 'bg-raised2 text-text shadow-sm' : 'text-text3 hover:text-text2',
                )
        return (
          <button
            key={item.id}
            type="button"
            role="tab"
            data-tab={item.id}
            aria-selected={selected}
            tabIndex={selected ? 0 : -1}
            disabled={item.disabled}
            onClick={() => onChange(item.id)}
            className={cn(base, style, variant === 'segment' && 'flex-1')}
          >
            {item.label}
            {item.count != null && (
              <span
                className={cn(
                  'num rounded-full px-1.5 text-micro',
                  selected ? 'bg-white/10 text-current' : 'bg-white/6 text-text3',
                )}
              >
                {item.count}
              </span>
            )}
          </button>
        )
      })}
    </div>
  )
}

export interface PageTabsProps<T extends string = string>
  extends Omit<TabsProps<T>, 'variant'> {
  variant?: 'underline' | 'pills'
}

/** Standard page-level tab bar (defaults to boxed pills). */
export function PageTabs<T extends string = string>({
  variant = 'pills',
  ...props
}: PageTabsProps<T>) {
  return <Tabs<T> {...props} variant={variant} />
}

/** Local segmented control built on the shared Tabs roving-focus contract. */
export function SegmentedControl<T extends string = string>({
  size = 'sm',
  fullWidth = true,
  ...props
}: Omit<TabsProps<T>, 'variant'>) {
  return <Tabs<T> {...props} variant="segment" size={size} fullWidth={fullWidth} />
}

export interface PageNavItem {
  id: string
  label: ReactNode
  active?: boolean
  onClick?: () => void
  href?: string
}

/** Shared pill navigation row for section links/actions that are not ARIA tabs. */
export function PageNav({
  items,
  ariaLabel,
  className,
}: {
  items: PageNavItem[]
  ariaLabel: string
  className?: string
}) {
  return (
    <nav
      aria-label={ariaLabel}
      className={cn(
        'flex items-center gap-0.5 rounded-full border border-line bg-surface/80 p-0.5',
        className,
      )}
    >
      {items.map((item) => {
        const classes = cn(
          'inline-flex items-center gap-1 rounded-full px-3 py-1 text-xs font-medium whitespace-nowrap transition-colors',
          item.active ? 'bg-purple-strong text-on-primary font-semibold' : 'text-text2 hover:text-white',
        )
        if (item.href) {
          return (
            <Link key={item.id} to={item.href} className={classes}>
              {item.label}
            </Link>
          )
        }
        return (
          <button
            key={item.id}
            type="button"
            aria-current={item.active ? 'page' : undefined}
            className={classes}
            onClick={item.onClick}
          >
            {item.label}
          </button>
        )
      })}
    </nav>
  )
}
