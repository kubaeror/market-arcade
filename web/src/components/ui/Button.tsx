import { forwardRef, type ButtonHTMLAttributes, type ReactNode } from 'react'
import { Loader2 } from 'lucide-react'

import { cn } from '../../lib/cn'

export type ButtonVariant =
  | 'primary'
  | 'market'
  | 'secondary'
  | 'ghost'
  | 'outline'
  | 'danger'
  | 'success'
  | 'mint'
  | 'white'

export type ButtonSize = 'xs' | 'sm' | 'md' | 'lg'

const VARIANTS: Record<ButtonVariant, string> = {
  primary:
    'bg-gradient-to-b from-[#7560ec] to-[#6f58e6] text-white shadow-[0_8px_20px_-12px_rgba(128,108,245,0.85)] hover:from-[#7059e8] hover:to-[#6952df]',
  market:
    'bg-gradient-to-b from-[#d7dbff] to-[#b7a7ff] text-[#100f14] shadow-[0_8px_20px_-12px_rgba(183,167,255,0.75)] hover:from-[#e3e6ff] hover:to-[#c6baff]',
  secondary: 'border border-line bg-raised text-text hover:border-line-strong hover:bg-raised2',
  ghost: 'text-text2 hover:bg-white/6 hover:text-text',
  outline: 'border border-lavender-dim/50 text-lavender-dim hover:border-lavender-dim hover:bg-lavender-dim/10',
  danger: 'bg-loss text-[#24050b] hover:bg-[#ff7b90]',
  success: 'bg-mint text-[#06170e] hover:bg-[#5bffa4]',
  mint: 'bg-gradient-to-r from-[#a4ffc0] via-[#7dffaa] to-mint text-[#08150d] italic shadow-[0_8px_20px_-12px_rgba(38,255,133,0.8)] hover:brightness-105',
  white: 'bg-white text-[#14121b] hover:bg-[#eceaf5]',
}

const SIZES: Record<ButtonSize, string> = {
  xs: 'h-7 px-2.5 text-[11px] gap-1 rounded-lg',
  sm: 'h-8 px-3 text-xs gap-1.5 rounded-[9px]',
  md: 'h-10 px-4 text-sm gap-2 rounded-control',
  lg: 'h-12 px-6 text-[15px] gap-2 rounded-[10px]',
}

export interface ButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: ButtonVariant
  size?: ButtonSize
  loading?: boolean
  fullWidth?: boolean
  leftIcon?: ReactNode
  rightIcon?: ReactNode
}

export const buttonClasses = (variant: ButtonVariant = 'primary', size: ButtonSize = 'md') =>
  cn(
    'inline-flex cursor-pointer select-none items-center justify-center font-display font-semibold whitespace-nowrap transition-all duration-150 active:translate-y-px disabled:pointer-events-none disabled:opacity-45',
    VARIANTS[variant],
    SIZES[size],
  )

export const Button = forwardRef<HTMLButtonElement, ButtonProps>(function Button(
  {
    variant = 'primary',
    size = 'md',
    loading = false,
    fullWidth = false,
    leftIcon,
    rightIcon,
    className,
    children,
    disabled,
    type = 'button',
    ...rest
  },
  ref,
) {
  return (
    <button
      ref={ref}
      type={type}
      className={cn(buttonClasses(variant, size), fullWidth && 'w-full', className)}
      disabled={disabled || loading}
      aria-busy={loading || undefined}
      {...rest}
    >
      {loading ? <Loader2 className="size-4 animate-spin" aria-hidden /> : leftIcon}
      {children}
      {!loading && rightIcon}
    </button>
  )
})
