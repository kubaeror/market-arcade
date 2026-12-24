import type { ReactNode } from 'react'

import { cn } from '../../lib/cn'

export interface PageHeaderProps {
  icon?: ReactNode
  eyebrow?: ReactNode
  title: ReactNode
  subtitle?: ReactNode
  badges?: ReactNode
  actions?: ReactNode
  headingLevel?: 'h1' | 'h2'
  /** Use the subtle shared hero surface for storefront landing headers. */
  hero?: boolean
  /** Optional supporting content rendered under the header row (hero stats etc.). */
  children?: ReactNode
  /** Accessible name for the header landmark region. */
  ariaLabel?: string
  /** ID of an external element labelling the region. */
  ariaLabelledBy?: string
  /** Optional id applied to the heading (for `ariaLabelledBy` wiring). */
  titleId?: string
  className?: string
  testId?: string
}

/**
 * Compact page header shared by storefront and tool pages: optional icon tile,
 * micro-label eyebrow, one title scale, optional badges/subtitle/actions.
 * Replaces the oversized gradient heroes; `hero` adds only a subtle tokenized
 * surface behind the same compact layout.
 */
export function PageHeader({
  icon,
  eyebrow,
  title,
  subtitle,
  badges,
  actions,
  headingLevel = 'h1',
  hero = false,
  children,
  ariaLabel,
  ariaLabelledBy,
  titleId,
  className,
  testId,
}: PageHeaderProps) {
  const Heading = headingLevel
  return (
    <section
      data-testid={testId}
      aria-label={ariaLabel}
      aria-labelledby={ariaLabelledBy}
      className={cn(
        'relative overflow-hidden rounded-panel border border-line shadow-card',
        hero ? 'hero-surface' : 'bg-surface',
        className,
      )}
    >
      <div className="relative flex flex-wrap items-start justify-between gap-3 px-4 py-3 lg:px-4">
        <div className="flex min-w-0 items-start gap-3">
          {icon && (
            <span
              className="flex size-10 shrink-0 items-center justify-center rounded-control border border-purple/35 bg-purple/15 text-lavender"
              aria-hidden
            >
              {icon}
            </span>
          )}
          <div className="min-w-0">
            {eyebrow && (
              <p className="micro-label flex items-center gap-1.5 text-lavender-dim">{eyebrow}</p>
            )}
            <div className="mt-0.5 flex flex-wrap items-center gap-2">
              <Heading
                id={titleId}
                className="font-display text-xl leading-tight font-bold tracking-tight text-text sm:text-2xl"
              >
                {title}
              </Heading>
              {badges}
            </div>
            {subtitle && (
              <p className="mt-1 max-w-3xl text-xs leading-relaxed text-text2">{subtitle}</p>
            )}
          </div>
        </div>
        {actions && (
          <div className="flex shrink-0 flex-wrap items-center gap-2">{actions}</div>
        )}
      </div>
      {children && <div className="relative px-4 pb-4 lg:px-4">{children}</div>}
    </section>
  )
}

/** Storefront variant of the compact header; same layout with the shared hero surface. */
export function StorefrontPageHeader(props: Omit<PageHeaderProps, 'hero'>) {
  return <PageHeader {...props} hero />
}
