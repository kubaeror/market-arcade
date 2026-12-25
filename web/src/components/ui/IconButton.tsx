import { forwardRef, type ButtonHTMLAttributes } from 'react'

import { cn } from '../../lib/cn'

export interface IconButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  label: string
  tone?: 'default' | 'lavender' | 'lavender-dim' | 'danger' | 'ghost'
  size?: 'xs' | 'sm' | 'md'
  /** `round` for top-bar chrome, `control` (default) for in-page controls. */
  shape?: 'control' | 'round'
  active?: boolean
}

const TONES: Record<NonNullable<IconButtonProps['tone']>, string> = {
  default: 'text-text2 hover:bg-white/8 hover:text-text',
  lavender: 'text-lavender hover:bg-purple/20',
  'lavender-dim': 'text-lavender-dim hover:bg-purple/20',
  danger: 'text-loss hover:bg-loss/12',
  ghost: 'text-text3 hover:bg-white/5 hover:text-text',
}

const SIZES: Record<NonNullable<IconButtonProps['size']>, string> = {
  xs: 'size-6',
  sm: 'size-7',
  md: 'size-9',
}

export const IconButton = forwardRef<HTMLButtonElement, IconButtonProps>(function IconButton(
  {
    label,
    tone = 'default',
    size = 'md',
    shape = 'control',
    active = false,
    className,
    children,
    type = 'button',
    ...rest
  },
  ref,
) {
  return (
    <button
      ref={ref}
      type={type}
      aria-label={label}
      title={label}
      aria-pressed={active || undefined}
      className={cn(
        'inline-flex shrink-0 items-center justify-center transition-colors disabled:pointer-events-none disabled:opacity-40',
        shape === 'round' ? 'rounded-full' : 'rounded-control',
        SIZES[size],
        TONES[tone],
        active && 'bg-white/10 text-text',
        className,
      )}
      {...rest}
    >
      {children}
    </button>
  )
})
