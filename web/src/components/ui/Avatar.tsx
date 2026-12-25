import { cn } from '../../lib/cn'

export interface AvatarProps {
  initials: string
  color?: string
  accent?: string
  size?: 'xs' | 'sm' | 'md' | 'lg' | 'xl'
  className?: string
  label?: string
}

const SIZES = {
  xs: 'size-7 text-micro',
  sm: 'size-9 text-xs',
  md: 'size-11 text-sm',
  lg: 'size-14 text-base',
  xl: 'size-20 text-xl',
} as const

/** Initials avatar with contact/profile palette (never depends on external images). */
export function Avatar({
  initials,
  color = '#2e5d8f',
  accent = '#7fb2e5',
  size = 'md',
  className,
  label,
}: AvatarProps) {
  return (
    <span
      role={label ? 'img' : undefined}
      aria-label={label}
      aria-hidden={label ? undefined : true}
      className={cn(
        'relative inline-flex shrink-0 items-center justify-center rounded-2xl border font-display font-bold tracking-tight text-white shadow-card',
        SIZES[size],
        className,
      )}
      style={{
        borderColor: `${accent}55`,
        background: `linear-gradient(140deg, ${color} 0%, ${color}cc 55%, var(--color-canvas) 130%)`,
      }}
    >
      <span className="relative z-10 drop-shadow">{initials.slice(0, 3).toUpperCase()}</span>
      <span
        aria-hidden
        className="pointer-events-none absolute inset-0 rounded-2xl"
        style={{ boxShadow: `inset 0 0 0 1px ${accent}22, inset 0 12px 24px -14px ${accent}88` }}
      />
    </span>
  )
}
