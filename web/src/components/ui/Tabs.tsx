import type { KeyboardEvent, ReactNode } from 'react'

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
  size?: 'sm' | 'md'
  ariaLabel?: string
  className?: string
  fullWidth?: boolean
}

/** Accessible tab strip (roving focus with arrow keys). */
export function Tabs<T extends string = string>({
  items,
  value,
  onChange,
  variant = 'underline',
  size = 'md',
  ariaLabel,
  className,
  fullWidth = false,
}: TabsProps<T>) {
  const enabled = items.filter((item) => !item.disabled)
  const currentIndex = enabled.findIndex((item) => item.id === value)

  const handleKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.key !== 'ArrowRight' && event.key !== 'ArrowLeft') {
      return
    }
    event.preventDefault()
    if (enabled.length === 0) {
      return
    }
    const delta = event.key === 'ArrowRight' ? 1 : -1
    const base = currentIndex < 0 ? 0 : currentIndex
    const next = enabled[(base + delta + enabled.length) % enabled.length]
    if (next) {
      onChange(next.id)
      const node = event.currentTarget.querySelector<HTMLButtonElement>(`[data-tab="${next.id}"]`)
      node?.focus()
    }
  }

  return (
    <div
      role="tablist"
      aria-label={ariaLabel}
      onKeyDown={handleKeyDown}
      className={cn(
        'flex min-w-0 max-w-full items-center gap-1 overflow-x-auto scrollbar-none',
        variant === 'underline' && 'border-b border-line',
        fullWidth && 'w-full',
        className,
      )}
    >
      {items.map((item) => {
        const selected = item.id === value
        const base = cn(
          'inline-flex items-center justify-center gap-1.5 font-display font-semibold whitespace-nowrap transition-colors disabled:pointer-events-none disabled:opacity-40',
          size === 'sm' ? 'h-8 px-2.5 text-xs' : 'h-9 px-3 text-[13px]',
          fullWidth && 'flex-1',
        )
        const style =
          variant === 'underline'
            ? cn(
                'border-b-2 -mb-px rounded-t-md',
                selected
                  ? 'border-lavender text-text'
                  : 'border-transparent text-text3 hover:text-text2',
              )
            : variant === 'pills'
              ? cn(
                  'rounded-full border',
                  selected
                    ? 'border-purple/50 bg-purple/20 text-lavender'
                    : 'border-transparent text-text3 hover:bg-white/5 hover:text-text',
                )
              : cn(
                  'rounded-[9px]',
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
                  'num rounded-full px-1.5 text-[10px]',
                  selected ? 'bg-white/10 text-current' : 'bg-white/6 text-text3',
                )}
              >
                {item.count}
              </span>
            )}
          </button>
        )
      })}
      {variant === 'segment' && (
        <span className="pointer-events-none absolute" aria-hidden data-segment-marker />
      )}
    </div>
  )
}
