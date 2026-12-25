import type { ButtonHTMLAttributes, ReactNode } from 'react'
import { Zap } from 'lucide-react'

import { cn } from '../../lib/cn'

export interface InstantSellButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  /** `sm` for shell chrome, `md` for modal/mobile CTA, `lg` for landing hero. */
  size?: 'sm' | 'md' | 'lg'
  fullWidth?: boolean
  label?: ReactNode
  hideIcon?: boolean
  /** Collapse the text label to a screen-reader-only span below `sm`. */
  responsiveLabel?: boolean
}

/**
 * Single source for the mint Instant Sell CTA (Retina-safe hit target, shared
 * gradient utility). Replaces the copy-pasted gradient buttons in TopBar,
 * MobileNavDrawer and LandingHeader.
 */
export function InstantSellButton({
  size = 'sm',
  fullWidth = false,
  label = 'Instant Sell',
  hideIcon = false,
  responsiveLabel = false,
  className,
  type = 'button',
  children,
  ...rest
}: InstantSellButtonProps) {
  return (
    <button
      type={type}
      aria-label={
        typeof (children ?? label) === 'string' ? ((children ?? label) as string) : undefined
      }
      className={cn(
        'gradient-instant-sell inline-flex items-center justify-center gap-1.5 rounded-control font-black tracking-tight text-on-mint uppercase italic shadow-[0_8px_20px_-12px_rgba(38,255,133,0.85)] transition-all hover:brightness-105 disabled:pointer-events-none disabled:opacity-45',
        size === 'sm' && 'h-9 px-2.5 text-xs sm:px-3.5',
        size === 'md' && 'h-10 px-4 text-sm',
        size === 'lg' && 'h-11 px-5 text-sm',
        fullWidth && 'w-full',
        className,
      )}
      {...rest}
    >
      {!hideIcon && <Zap className="size-4 fill-current" aria-hidden />}
      {children ??
        (responsiveLabel ? (
          <>
            <span className="hidden sm:inline">{label}</span>
            <span className="sr-only sm:hidden">{label}</span>
          </>
        ) : (
          label
        ))}
    </button>
  )
}
