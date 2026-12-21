import { cn } from '../../lib/cn'

export function Skeleton({ className }: { className?: string }) {
  return (
    <div
      aria-hidden
      className={cn('skeleton-shimmer rounded-lg bg-white/5', className)}
    />
  )
}

export function SkeletonCard({ className }: { className?: string }) {
  return (
    <div className={cn('card-surface overflow-hidden p-3', className)} aria-hidden>
      <Skeleton className="aspect-[4/3] w-full rounded-xl" />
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

export function SkeletonRows({ rows = 5 }: { rows?: number }) {
  return (
    <div className="space-y-2" aria-hidden>
      {Array.from({ length: rows }).map((_, index) => (
        <Skeleton key={index} className="h-10 w-full" />
      ))}
    </div>
  )
}
