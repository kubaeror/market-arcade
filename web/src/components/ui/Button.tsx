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
export type ButtonSize = 'xs' | 'sm' | 'md' | 'lg'

const VARIANTS: Record<ButtonVariant, string> = {
  primary:
    'bg-gradient-to-b from-[#ffd77a] to-gold text-[#1a1405] shadow-[0_8px_20px_-12px_rgba(245,196,81,0.8)] hover:from-[#ffe39a] hover:to-[#f0b93c]',
  market:
    'bg-gradient-to-b from-[#5de0d4] to-cyan text-[#04211f] shadow-[0_8px_20px_-12px_rgba(57,208,195,0.8)] hover:from-[#7aeae0] hover:to-[#2bbdb2]',
  secondary: 'bg-raised text-text border border-line hover:border-line-strong hover:bg-raised2',
  ghost: 'text-text2 hover:bg-white/5 hover:text-text',
  outline: 'border border-cyan/50 text-cyan hover:bg-cyan/10 hover:border-cyan',
  danger: 'bg-loss/90 text-[#260606] hover:bg-loss',
  success: 'bg-profit/90 text-[#032014] hover:bg-profit',
}

const SIZES: Record<ButtonSize, string> = {
  xs: 'h-7 px-2.5 text-[11px] gap-1 rounded-lg',
  sm: 'h-8 px-3 text-xs gap-1.5 rounded-[9px]',
  md: 'h-10 px-4 text-sm gap-2 rounded-control',
  lg: 'h-12 px-6 text-[15px] gap-2 rounded-[12px]',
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
    'inline-flex select-none items-center justify-center font-display font-semibold whitespace-nowrap transition-all duration-150 active:translate-y-px disabled:pointer-events-none disabled:opacity-45',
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
