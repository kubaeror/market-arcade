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
  | 'active'

export type ButtonSize = 'xs' | 'sm' | 'md' | 'lg'

const VARIANTS: Record<ButtonVariant, string> = {
  primary:
    'gradient-primary text-on-primary shadow-[0_8px_20px_-12px_rgba(128,108,245,0.85)] hover:brightness-110',
  market:
    'gradient-market text-on-accent shadow-[0_8px_20px_-12px_rgba(183,167,255,0.75)] hover:brightness-105',
  secondary: 'border border-line bg-raised text-text hover:border-line-strong hover:bg-raised2',
  ghost: 'text-text2 hover:bg-white/6 hover:text-text',
  outline: 'border border-lavender-dim/50 text-lavender-dim hover:border-lavender-dim hover:bg-lavender-dim/10',
  danger: 'bg-loss text-on-mint hover:brightness-110',
  success: 'bg-mint text-on-mint hover:brightness-110',
  mint: 'gradient-instant-sell text-on-mint italic shadow-[0_8px_20px_-12px_rgba(38,255,133,0.8)] hover:brightness-105',
  white: 'bg-white text-on-accent hover:bg-lavender',
  active:
    'border border-purple/35 bg-purple/15 text-lavender hover:border-purple/50 hover:bg-purple/20',
}

const SIZES: Record<ButtonSize, string> = {
  xs: 'h-7 px-2.5 text-micro gap-1 rounded-control',
  sm: 'h-8 px-3 text-xs gap-1.5 rounded-control',
  md: 'h-10 px-4 text-sm gap-2 rounded-control',
  lg: 'h-12 px-6 text-body-lg gap-2 rounded-card',
}

export const buttonClasses = (variant: ButtonVariant = 'primary', size: ButtonSize = 'md') =>
  cn(
    'inline-flex cursor-pointer select-none items-center justify-center font-display font-semibold whitespace-nowrap transition-all duration-150 active:translate-y-px disabled:pointer-events-none disabled:opacity-45',
    VARIANTS[variant],
    SIZES[size],
  )
