import { forwardRef, type ButtonHTMLAttributes } from 'react'

import { cn } from '../../lib/cn'

export interface IconButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  label: string
  tone?: 'default' | 'lavender' | 'lavender-dim' | 'danger' | 'ghost'
  size?: 'sm' | 'md'
  active?: boolean
}

const TONES: Record<NonNullable<IconButtonProps['tone']>, string> = {
  default: 'text-text2 hover:bg-white/8 hover:text-text',
  lavender: 'text-lavender hover:bg-purple/20',
  'lavender-dim': 'text-lavender-dim hover:bg-purple/20',
  danger: 'text-loss hover:bg-loss/12',
  ghost: 'text-text3 hover:bg-white/5 hover:text-text',
}

export const IconButton = forwardRef<HTMLButtonElement, IconButtonProps>(function IconButton(
  { label, tone = 'default', size = 'md', active = false, className, children, type = 'button', ...rest },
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
        'inline-flex shrink-0 items-center justify-center rounded-control transition-colors disabled:pointer-events-none disabled:opacity-40',
        size === 'sm' ? 'size-7' : 'size-9',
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
