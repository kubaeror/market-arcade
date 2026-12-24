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
  /** `feature` renders the intro-style header used above venue sections. */
  headerVariant?: 'compact' | 'feature'
  headerClassName?: string
  bodyClassName?: string
}

const PANEL_ACCENTS = {
  default: 'border-line',
  brand: 'border-purple/30',
  mint: 'border-mint/25',
  lavender: 'border-lavender/25',
  'lavender-dim': 'border-lavender-dim/25',
} as const

const FEATURE_ICON_TONES = {
  default: 'border-line bg-raised text-text2',
  brand: 'border-purple/30 bg-purple/10 text-lavender',
  mint: 'border-mint/30 bg-mint/10 text-mint',
  lavender: 'border-lavender/30 bg-lavender/10 text-lavender',
  'lavender-dim': 'border-lavender-dim/30 bg-lavender-dim/10 text-lavender-dim',
} as const

const COMPACT_ICON_TONES = {
  default: 'text-text2',
  brand: 'text-lavender',
  mint: 'text-mint',
  lavender: 'text-lavender',
  'lavender-dim': 'text-lavender-dim',
} as const

export function Panel({
  title,
  subtitle,
  action,
  icon,
  tone = 'default',
  headerVariant = 'compact',
  headerClassName,
  className,
  bodyClassName,
  children,
  ...rest
}: PanelProps) {
  const hasHeader = Boolean(title || subtitle || action || icon)
  const hasBody = children != null && children !== false
  const feature = headerVariant === 'feature'
  return (
    <section
      className={cn('panel-surface overflow-hidden border', PANEL_ACCENTS[tone], className)}
      {...rest}
    >
      {hasHeader && (
        <header
          className={cn(
            'flex gap-3',
            feature ? 'flex-col p-4 lg:flex-row lg:items-center lg:justify-between' : 'items-center justify-between px-4 py-3',
            hasBody && 'border-b border-line',
            headerClassName,
          )}
        >
          <div className={cn('flex min-w-0', feature ? 'items-start gap-3' : 'items-center gap-2.5')}>
            {icon && (
              <span
                className={cn(
                  'flex shrink-0 items-center justify-center border bg-raised',
                  feature ? 'size-10 rounded-card' : 'size-8 rounded-card',
                  feature ? FEATURE_ICON_TONES[tone] : cn('border-line', COMPACT_ICON_TONES[tone]),
                )}
              >
                {icon}
              </span>
            )}
            <div className="min-w-0">
              {title && (
                <h2
                  className={cn(
                    'font-display font-semibold tracking-tight text-text',
                    feature ? 'text-base' : 'truncate text-sm',
                  )}
                >
                  {title}
                </h2>
              )}
              {subtitle && (
                <p
                  className={cn(
                    feature
                      ? 'mt-0.5 max-w-2xl text-xs leading-relaxed text-text2'
                      : 'truncate text-xs text-text3',
                  )}
                >
                  {subtitle}
                </p>
              )}
            </div>
          </div>
          {action && (
            <div className={cn('flex shrink-0 items-center gap-2', feature && 'flex-wrap')}>
              {action}
            </div>
          )}
        </header>
      )}
      {hasBody && <div className={cn('p-4', bodyClassName)}>{children}</div>}
    </section>
  )
}
