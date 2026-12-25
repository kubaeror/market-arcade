import type { ReactNode } from 'react'

import { cn } from '../../lib/cn'
import { ItemImage } from './ItemImage'

export interface ItemFrameProps {
  image?: string | null
  alt: string
  /** Catalog-supplied rarity/accent color tinted into the frame background. */
  color?: string | null
  className?: string
  imageClassName?: string
  /** Overlays such as quantity chips, rarity pill or selection controls. */
  children?: ReactNode
  eager?: boolean
}

/**
 * Shared item media frame: consistent rarity-tinted backdrop, border and inner
 * image treatment used by cards, container tiles, collection previews and
 * Trade-Up slots. Uses theme CSS variables so no raw hex leaks into callers.
 */
export function ItemFrame({
  image,
  alt,
  color,
  className,
  imageClassName,
  children,
  eager = false,
}: ItemFrameProps) {
  const tint = color ? `${color}26` : 'rgb(129 126 143 / 0.16)'
  return (
    <div
      className={cn(
        'relative overflow-hidden border border-line/80 has-[:focus-visible]:ring-2 has-[:focus-visible]:ring-lavender has-[:focus-visible]:ring-inset',
        className,
      )}
      style={{
        background: `radial-gradient(120% 100% at 50% 0%, ${tint} 0%, var(--color-hero-to) 68%)`,
      }}
    >
      <ItemImage
        image={image}
        alt={alt}
        className={cn('size-full', imageClassName)}
        glowColor={color ?? undefined}
        eager={eager}
      />
      {children}
    </div>
  )
}
