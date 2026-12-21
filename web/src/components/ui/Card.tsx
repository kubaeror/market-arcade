import type { HTMLAttributes, ReactNode } from 'react'

import { cn } from '../../lib/cn'

export interface CardProps extends HTMLAttributes<HTMLDivElement> {
  interactive?: boolean
  padded?: boolean
}

export function Card({ interactive = false, padded = true, className, ...rest }: CardProps) {
  return (
    <div
      className={cn(
        'card-surface relative',
        padded && 'p-4',
        interactive &&
          'transition-all duration-200 hover:-translate-y-0.5 hover:border-line-strong hover:shadow-pop',
        className,
      )}
      {...rest}
    />
  )
}

export interface PanelProps extends Omit<HTMLAttributes<HTMLElement>, 'title'> {
  title?: ReactNode
  subtitle?: ReactNode
  action?: ReactNode
  icon?: ReactNode
  tone?: 'default' | 'brand' | 'mint' | 'lavender' | 'lavender-dim'
  bodyClassName?: string
}

const PANEL_ACCENTS = {
  default: 'border-line',
  brand: 'border-purple/30',
  mint: 'border-mint/25',
  lavender: 'border-lavender/25',
  'lavender-dim': 'border-lavender-dim/25',
} as const

export function Panel({
  title,
  subtitle,
  action,
  icon,
  tone = 'default',
  className,
  bodyClassName,
  children,
  ...rest
}: PanelProps) {
  const hasHeader = Boolean(title || subtitle || action || icon)
  return (
    <section
      className={cn('panel-surface overflow-hidden border', PANEL_ACCENTS[tone], className)}
      {...rest}
    >
      {hasHeader && (
        <header className="flex items-center justify-between gap-3 border-b border-line px-4 py-3">
          <div className="flex min-w-0 items-center gap-2.5">
            {icon && (
              <span
                className={cn(
                  'flex size-8 shrink-0 items-center justify-center rounded-[9px] border border-line bg-raised',
                  tone === 'mint'
                    ? 'text-mint'
                    : tone === 'brand' || tone === 'lavender'
                      ? 'text-lavender'
                      : tone === 'lavender-dim'
                        ? 'text-lavender-dim'
                        : 'text-text2',
                )}
              >
                {icon}
              </span>
            )}
            <div className="min-w-0">
              {title && (
                <h2 className="truncate font-display text-sm font-semibold tracking-tight text-text">
                  {title}
                </h2>
              )}
              {subtitle && <p className="truncate text-xs text-text3">{subtitle}</p>}
            </div>
          </div>
          {action && <div className="flex shrink-0 items-center gap-2">{action}</div>}
        </header>
      )}
      <div className={cn('p-4', bodyClassName)}>{children}</div>
    </section>
  )
}
