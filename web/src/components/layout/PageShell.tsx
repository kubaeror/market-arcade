import type { ElementType, HTMLAttributes, ReactNode } from 'react'

import { cn } from '../../lib/cn'

export type PageShellWidth = 'wide' | 'reading' | 'public'

const PAGE_SHELL_WIDTHS: Record<PageShellWidth, string> = {
  wide: 'max-w-[1720px]',
  reading: 'max-w-[1320px]',
  public: 'max-w-[1200px]',
}

export interface PageShellProps extends HTMLAttributes<HTMLElement> {
  width?: PageShellWidth
  as?: ElementType
  children?: ReactNode
  /** Extra vertical rhythm overrides; defaults to the shared `space-y-4`. */
  spacing?: string
}

/**
 * Shared page root: owns the three approved content widths (wide 1720 for
 * storefront/trade/inventory, reading 1320, public 1200) and one responsive
 * gutter/vertical rhythm so pages no longer drift by route.
 */
export function PageShell({
  width = 'wide',
  as: Component = 'div',
  spacing = 'space-y-4',
  className,
  children,
  ...rest
}: PageShellProps) {
  return (
    <Component
      className={cn(
        'mx-auto w-full px-4 py-4 lg:px-5',
        spacing,
        PAGE_SHELL_WIDTHS[width],
        className,
      )}
      {...rest}
    >
      {children}
    </Component>
  )
}
