import type { ReactNode } from 'react'

import { cn } from '../../lib/cn'

export type SectionHeadingSize = 'sm' | 'md' | 'lg'

export interface SectionHeadingProps {
  title: ReactNode
  subtitle?: ReactNode
  icon?: ReactNode
  count?: number | string
  badge?: ReactNode
  action?: ReactNode
  size?: SectionHeadingSize
  as?: 'h2' | 'h3' | 'h4'
  className?: string
  id?: string
}

const SIZES: Record<SectionHeadingSize, string> = {
  sm: 'text-sm',
  md: 'text-base',
  lg: 'text-xl',
}

export function SectionHeading({
  title,
  subtitle,
  icon,
  count,
  badge,
  action,
  size = 'md',
  as: Heading = 'h2',
  className,
  id,
}: SectionHeadingProps) {
  return (
    <div className={cn('flex min-w-0 items-center justify-between gap-3', className)}>
      <div className="min-w-0">
        <div className="flex flex-wrap items-center gap-2">
          <Heading
            id={id}
            className={cn(
              'flex min-w-0 items-center gap-1.5 font-display leading-tight font-semibold tracking-tight text-text',
              SIZES[size],
            )}
          >
            {icon && (
              <span className="flex shrink-0 items-center text-lavender-dim" aria-hidden>
                {icon}
              </span>
            )}
            <span className="min-w-0 truncate">{title}</span>
            {count != null && (
              <span className="num shrink-0 rounded-full bg-purple/20 px-1.5 py-0.5 text-micro leading-none font-semibold text-lavender">
                {count}
              </span>
            )}
          </Heading>
          {badge}
        </div>
        {subtitle && <p className="mt-0.5 text-xs leading-relaxed text-text2">{subtitle}</p>}
      </div>
      {action && <div className="flex shrink-0 items-center gap-2">{action}</div>}
    </div>
  )
}
