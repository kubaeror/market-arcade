import { type ReactNode, useId, useRef } from 'react'
import { createPortal } from 'react-dom'
import { X } from 'lucide-react'

import { cn } from '../../lib/cn'
import { IconButton } from './IconButton'
import { useDialog } from './useDialog'

export interface DrawerProps {
  open: boolean
  onClose: () => void
  title?: ReactNode
  ariaLabel?: string
  subtitle?: ReactNode
  children: ReactNode
  footer?: ReactNode
  width?: 'sm' | 'md' | 'lg'
  side?: 'right' | 'left' | 'bottom'
  className?: string
  bodyClassName?: string
}

const WIDTHS = {
  sm: 'sm:w-[380px]',
  md: 'sm:w-[460px]',
  lg: 'sm:w-[620px]',
} as const

/** Accessible slide-over drawer (focus trap, Escape, backdrop). Mobile: full width. */
export function Drawer({
  open,
  onClose,
  title,
  ariaLabel,
  subtitle,
  children,
  footer,
  width = 'md',
  side = 'right',
  className,
  bodyClassName,
}: DrawerProps) {
  const panelRef = useRef<HTMLDivElement>(null)
  const titleId = useId()
  useDialog(open, onClose, panelRef)

  if (!open) {
    return null
  }

  const placement =
    side === 'bottom'
      ? 'inset-x-0 bottom-0 max-h-[88vh] w-full rounded-t-panel border-t border-line-strong animate-slide-up'
      : side === 'left'
        ? `inset-y-0 left-0 h-full w-full border-r border-line-strong ${WIDTHS[width]} sm:animate-slide-left`
        : `inset-y-0 right-0 h-full w-full border-l border-line-strong ${WIDTHS[width]} animate-slide-left`

  return createPortal(
    <div className="fixed inset-0 z-50">
      <div
        className="absolute inset-0 animate-fade-in bg-black/65 backdrop-blur-sm"
        onClick={onClose}
        aria-hidden
      />
      <div
        ref={panelRef}
        role="dialog"
        aria-modal="true"
        aria-label={title ? undefined : ariaLabel}
        aria-labelledby={title ? titleId : undefined}
        tabIndex={-1}
        className={cn(
          'absolute flex flex-col overflow-hidden bg-surface shadow-pop outline-none',
          placement,
          className,
        )}
      >
        <header className="flex items-start justify-between gap-3 border-b border-line px-5 py-4">
          <div className="min-w-0">
            {title && (
              <h2 id={titleId} className="font-display text-base font-semibold tracking-tight">
                {title}
              </h2>
            )}
            {subtitle && <p className="mt-0.5 text-xs text-text3">{subtitle}</p>}
          </div>
          <IconButton label="Close panel" tone="ghost" onClick={onClose}>
            <X className="size-4" />
          </IconButton>
        </header>
        <div className={cn('min-h-0 flex-1 overflow-y-auto px-5 py-4', bodyClassName)}>{children}</div>
        {footer && (
          <footer className="border-t border-line bg-raised/40 px-5 py-3.5">{footer}</footer>
        )}
      </div>
    </div>,
    document.body,
  )
}
