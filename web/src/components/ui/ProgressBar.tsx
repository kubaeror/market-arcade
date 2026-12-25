import { cn } from '../../lib/cn'

export interface ProgressBarProps {
  value: number
  max?: number
  tone?: 'lavender' | 'lavender-dim' | 'info' | 'profit' | 'loss' | 'warn'
  size?: 'xs' | 'sm' | 'md'
  label?: string
  className?: string
  showValue?: boolean
}

const TONES = {
  lavender: 'from-lavender to-lavender-dim',
  'lavender-dim': 'from-purple to-lavender-dim',
  info: 'from-purple to-lavender-dim',
  profit: 'from-profit to-emerald-600',
  loss: 'from-loss to-red-700',
  warn: 'from-warn to-amber-600',
} as const

export function ProgressBar({
  value,
  max = 100,
  tone = 'lavender-dim',
  size = 'sm',
  label,
  className,
  showValue = false,
}: ProgressBarProps) {
  const safeMax = max > 0 ? max : 1
  const ratio = Math.min(1, Math.max(0, value / safeMax))
  const pct = Math.round(ratio * 100)
  return (
    <div className={cn('space-y-1', className)}>
      {(label || showValue) && (
        <div className="flex items-center justify-between text-[11px] text-text3">
          {label && <span>{label}</span>}
          {showValue && <span className="num">{pct}%</span>}
        </div>
      )}
      <div
        role="progressbar"
        aria-valuemin={0}
        aria-valuemax={safeMax}
        aria-valuenow={Math.min(max, Math.max(0, value))}
        aria-label={label ?? 'Progress'}
        className={cn(
          'w-full overflow-hidden rounded-full bg-white/8',
          size === 'xs' ? 'h-1' : size === 'sm' ? 'h-1.5' : 'h-2.5',
        )}
      >
        <div
          className={cn('h-full rounded-full bg-gradient-to-r transition-[width] duration-300', TONES[tone])}
          style={{ width: `${pct}%` }}
        />
      </div>
    </div>
  )
}
