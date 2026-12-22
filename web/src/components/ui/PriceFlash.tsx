import { useEffect, useRef, useState, type ReactNode } from 'react'

import { cn } from '../../lib/cn'

/**
 * Subtle live price feedback: when the server-rendered integer price changes
 * across SSE/revision refreshes the value briefly flashes up/down. CSS disables
 * the animation under `prefers-reduced-motion`.
 */
export function PriceFlash({
  valueCents,
  children,
  className,
}: {
  valueCents: number
  children: ReactNode
  className?: string
}) {
  const previous = useRef(valueCents)
  const [direction, setDirection] = useState<'up' | 'down' | null>(null)
  useEffect(() => {
    if (previous.current === valueCents) {
      return
    }
    setDirection(valueCents > previous.current ? 'up' : 'down')
    previous.current = valueCents
    const timer = window.setTimeout(() => setDirection(null), 700)
    return () => window.clearTimeout(timer)
  }, [valueCents])
  return (
    <span
      className={cn(
        'inline-block rounded px-0.5',
        direction === 'up' && 'price-flash-up',
        direction === 'down' && 'price-flash-down',
        className,
      )}
      data-price-flash={direction ?? 'steady'}
    >
      {children}
    </span>
  )
}
