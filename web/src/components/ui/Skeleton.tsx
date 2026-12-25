import { cn } from '../../lib/cn'

export function Skeleton({ className }: { className?: string }) {
  return (
    <div
      aria-hidden
      className={cn('skeleton-shimmer rounded-lg bg-white/5', className)}
    />
  )
}

export interface SkeletonCardProps {
  className?: string
  /** `skin` matches the shared SkinCard geometry (p-2, 9px radius, 4:3 image). */
  variant?: 'default' | 'skin'
}

export function SkeletonCard({ className, variant = 'default' }: SkeletonCardProps) {
  if (variant === 'skin') {
    return (
      <div
        className={cn(
          'rounded-card border border-line bg-surface p-2 transition-all duration-150',
          className,
        )}
        aria-hidden
      >
        <div className="flex min-h-[22px] items-center justify-between gap-1">
          <Skeleton className="h-3.5 w-1/2 rounded-chip" />
          <Skeleton className="size-3.5 rounded-full" />
        </div>
        <Skeleton className="mt-1 aspect-[4/3] w-full rounded-inner" />
        <div className="mt-1.5">
          <Skeleton className="h-3 w-4/5" />
          <Skeleton className="mt-1 h-2.5 w-3/5" />
        </div>
        <div className="mt-1.5 flex items-end justify-between gap-2">
          <Skeleton className="h-4 w-20" />
          <Skeleton className="h-3 w-12" />
        </div>
        <div className="mt-2 flex items-center gap-1.5">
          <Skeleton className="h-8 flex-1 rounded-control" />
          <Skeleton className="size-8 rounded-control" />
        </div>
      </div>
    )
  }
  return (
    <div className={cn('card-surface overflow-hidden p-3', className)} aria-hidden>
      <Skeleton className="aspect-[4/3] w-full rounded-inner" />
      <Skeleton className="mt-3 h-3.5 w-3/4" />
      <Skeleton className="mt-2 h-2.5 w-1/2" />
      <Skeleton className="mt-3 h-2 w-full rounded-full" />
      <div className="mt-3 flex items-center justify-between gap-2">
        <Skeleton className="h-6 w-24" />
        <Skeleton className="h-8 w-20 rounded-control" />
      </div>
    </div>
  )
}

export function SkeletonRows({ rows = 5, label }: { rows?: number; label?: string }) {
  const rowsNode = (
    <div className="space-y-2" aria-hidden>
      {Array.from({ length: rows }).map((_, index) => (
        <Skeleton key={index} className="h-10 w-full" />
      ))}
    </div>
  )
  if (!label) {
    return <div aria-hidden>{rowsNode}</div>
  }
  return (
    <div role="status" aria-busy="true" aria-live="polite">
      {rowsNode}
      <span className="sr-only">{label}</span>
    </div>
  )
}

/** Accessible catalog card grid skeleton matching SkinCard geometry. */
export function SkeletonGrid({
  count = 12,
  label = 'Loading catalog…',
  className,
  columnsClassName = 'grid-cols-2 gap-2.5 sm:grid-cols-3 md:grid-cols-4 xl:grid-cols-5 min-[1720px]:grid-cols-6',
  cardClassName,
  variant = 'skin',
}: {
  count?: number
  label?: string
  className?: string
  /** Override the responsive column contract for denser grids (e.g. Trade). */
  columnsClassName?: string
  cardClassName?: string
  variant?: 'default' | 'skin'
}) {
  return (
    <div role="status" aria-busy="true" aria-live="polite">
      <div className={cn('grid', columnsClassName, className)} aria-hidden>
        {Array.from({ length: count }).map((_, index) => (
          <SkeletonCard key={index} variant={variant} className={cardClassName} />
        ))}
      </div>
      <span className="sr-only">{label}</span>
    </div>
  )
}
