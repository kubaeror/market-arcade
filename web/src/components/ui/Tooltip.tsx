import { type ReactNode, useId, useState } from 'react'

import { cn } from '../../lib/cn'

export interface TooltipProps {
  content: ReactNode
  children: ReactNode
  side?: 'top' | 'bottom' | 'left' | 'right'
  className?: string
}

/** Lightweight hover/focus tooltip (no portal; keep inside non-clipped containers). */
export function Tooltip({ content, children, side = 'top', className }: TooltipProps) {
  const [open, setOpen] = useState(false)
  const id = useId()
  const position =
    side === 'bottom'
      ? 'top-full left-1/2 mt-2 -translate-x-1/2'
      : side === 'left'
        ? 'right-full top-1/2 mr-2 -translate-y-1/2'
        : side === 'right'
          ? 'left-full top-1/2 ml-2 -translate-y-1/2'
          : 'bottom-full left-1/2 mb-2 -translate-x-1/2'

  return (
    <span
      className={cn('relative inline-flex', className)}
      onMouseEnter={() => setOpen(true)}
      onMouseLeave={() => setOpen(false)}
      onFocus={() => setOpen(true)}
      onBlur={() => setOpen(false)}
      aria-describedby={open ? id : undefined}
    >
      {children}
      {open && (
        <span
          id={id}
          role="tooltip"
          className={cn(
            'pointer-events-none absolute z-40 w-max max-w-[240px] rounded-lg border border-line-strong bg-[#100f14f2] px-2.5 py-1.5 text-left text-[11px] leading-snug font-normal normal-case tracking-normal text-text shadow-pop animate-fade-in',
            position,
          )}
        >
          {content}
        </span>
      )}
    </span>
  )
}
