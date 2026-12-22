import { Heart } from 'lucide-react'

import { cn } from '../../lib/cn'
import { itemDisplayName } from '../../lib/skuDisplay'

export interface WatchlistButtonProps {
  sku: string
  displayName?: string
  watched: boolean
  pending?: boolean
  onToggle: (sku: string, next: boolean) => void
  className?: string
  withLabel?: boolean
  size?: 'sm' | 'md'
}

export function WatchlistButton({
  sku,
  displayName,
  watched,
  pending = false,
  onToggle,
  className,
  withLabel = false,
  size = 'sm',
}: WatchlistButtonProps) {
  const itemName = itemDisplayName({ name: displayName, sku })
  const label = watched ? `Remove ${itemName} from watchlist` : `Add ${itemName} to watchlist`
  return (
    <button
      type="button"
      aria-label={label}
      aria-pressed={watched}
      disabled={pending}
      title={watched ? 'Watched — click to remove' : 'Add to watchlist'}
      onClick={(event) => {
        event.preventDefault()
        event.stopPropagation()
        if (!pending) {
          onToggle(sku, !watched)
        }
      }}
      className={cn(
        'inline-flex items-center justify-center gap-1.5 rounded-full border transition-all duration-150 disabled:opacity-50',
        withLabel ? 'h-9 px-3 text-xs font-medium' : size === 'sm' ? 'size-7' : 'size-9',
        watched
          ? 'border-lavender/45 bg-lavender/15 text-lavender'
          : 'border-line bg-black/35 text-text2 hover:border-lavender/40 hover:text-lavender',
        className,
      )}
    >
      <Heart
        className={cn(size === 'sm' && !withLabel ? 'size-3.5' : 'size-4', watched && 'fill-current')}
        aria-hidden
      />
      {withLabel && <span>{watched ? 'Watching' : 'Watchlist'}</span>}
    </button>
  )
}
