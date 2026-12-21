import { cn } from '../../lib/cn'

/** Thin rarity accent bar using the catalog-supplied rarity color. */
export function RarityBar({
  color,
  className,
  thickness = 'normal',
}: {
  color: string
  className?: string
  thickness?: 'thin' | 'normal'
}) {
  return (
    <div
      aria-hidden
      className={cn(
        'w-full overflow-hidden rounded-full',
        thickness === 'thin' ? 'h-0.5' : 'h-1',
        className,
      )}
      style={{
        background: `linear-gradient(90deg, ${color} 0%, ${color}cc 55%, transparent 100%)`,
      }}
    />
  )
}
