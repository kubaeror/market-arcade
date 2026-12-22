import { Skeleton } from '../ui/Skeleton'

/** Lightweight inline loading placeholder for code-split tab sections. */
export function SectionSkeleton({ label = 'Loading section…' }: { label?: string }) {
  return (
    <div className="panel-surface p-4" role="status" aria-label={label}>
      <div className="space-y-2" aria-hidden>
        {Array.from({ length: 5 }).map((_, index) => (
          <Skeleton key={index} className="h-10 w-full" />
        ))}
      </div>
      <span className="sr-only">{label}</span>
    </div>
  )
}

/** In-shell loading placeholder while a route chunk downloads. */
export function RouteSkeleton() {
  return (
    <div
      className="mx-auto max-w-[1720px] space-y-4 px-4 py-4 lg:px-6"
      role="status"
      aria-label="Loading page"
    >
      <div className="panel-surface space-y-3 p-5">
        <Skeleton className="h-6 w-64" />
        <Skeleton className="h-3 w-96 max-w-full" />
        <Skeleton className="h-9 w-72 max-w-full" />
      </div>
      <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
        {Array.from({ length: 8 }).map((_, index) => (
          <Skeleton key={index} className="h-48 w-full rounded-card" />
        ))}
      </div>
      <span className="sr-only">Loading page…</span>
    </div>
  )
}
