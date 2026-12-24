import type { ReactNode } from 'react'
import { LayoutGrid, List } from 'lucide-react'

import { cn } from '../../lib/cn'

export interface ViewToggleOption<T extends string = string> {
  id: T
  label: string
  icon?: ReactNode
}

export interface ViewToggleProps<T extends string = string> {
  value: T
  onChange: (value: T) => void
  options?: Array<ViewToggleOption<T>>
  ariaLabel?: string
  className?: string
}

const DEFAULT_OPTIONS: Array<ViewToggleOption<'grid' | 'list'>> = [
  { id: 'grid', label: 'Grid view', icon: <LayoutGrid className="size-3.5" aria-hidden /> },
  { id: 'list', label: 'List view', icon: <List className="size-3.5" aria-hidden /> },
]

/** Shared grid/list segmented toggle (one active tone/style across venues). */
export function ViewToggle<T extends string = 'grid' | 'list'>({
  value,
  onChange,
  options,
  ariaLabel = 'Layout',
  className,
}: ViewToggleProps<T>) {
  const items = (options ?? (DEFAULT_OPTIONS as Array<ViewToggleOption<T>>))
  return (
    <div
      role="group"
      aria-label={ariaLabel}
      className={cn(
        'flex items-center gap-0.5 rounded-control border border-line bg-canvas/60 p-0.5',
        className,
      )}
    >
      {items.map((option) => {
        const active = option.id === value
        return (
          <button
            key={option.id}
            type="button"
            aria-label={option.label}
            aria-pressed={active}
            title={option.label}
            onClick={() => onChange(option.id)}
            className={cn(
              'flex size-7 items-center justify-center rounded-control transition-colors',
              active ? 'control-selected' : 'text-text3 hover:text-text',
            )}
          >
            {option.icon}
          </button>
        )
      })}
    </div>
  )
}
