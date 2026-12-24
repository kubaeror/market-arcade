import { useState } from 'react'

import { cn } from '../../lib/cn'

export interface ItemImageProps {
  image: string | null | undefined
  alt: string
  className?: string
  imgClassName?: string
  glowColor?: string
  eager?: boolean
}

/**
 * Catalog image from `/images/{file}` with graceful fallback to the server's
 * original placeholder (and, if even that fails, a subtle brand monogram).
 */
export function ItemImage({
  image,
  alt,
  className,
  imgClassName,
  glowColor,
  eager = false,
}: ItemImageProps) {
  const [stage, setStage] = useState<'primary' | 'placeholder' | 'empty'>(
    image ? 'primary' : 'placeholder',
  )
  const [lastImage, setLastImage] = useState(image)
  if (image !== lastImage) {
    setLastImage(image)
    setStage(image ? 'primary' : 'placeholder')
  }

  const src =
    stage === 'primary' && image
      ? `/images/${encodeURIComponent(image)}`
      : stage === 'placeholder'
        ? '/images/placeholder-item.svg'
        : null

  return (
    <div className={cn('relative isolate z-0 flex items-center justify-center overflow-hidden', className)}>
      {glowColor && (
        <div
          aria-hidden
          className="pointer-events-none absolute inset-0 opacity-60"
          style={{
            background: `radial-gradient(60% 55% at 50% 48%, ${glowColor}38, transparent 72%)`,
          }}
        />
      )}
      {src ? (
        <img
          src={src}
          alt={alt}
          loading={eager ? 'eager' : 'lazy'}
          decoding="async"
          draggable={false}
          onError={() => setStage((current) => (current === 'primary' ? 'placeholder' : 'empty'))}
          className={cn(
            'relative z-10 max-h-full max-w-full object-contain drop-shadow-[0_12px_18px_rgba(0,0,0,0.55)] transition-transform duration-300 group-hover:scale-[1.04]',
            imgClassName,
          )}
        />
      ) : (
        <div className="relative z-10 flex flex-col items-center gap-1 text-text3">
          <img src="/vault-mark.svg" alt="" className="size-8 opacity-60" />
          <span className="text-[10px] tracking-wide uppercase">VAULT730</span>
        </div>
      )}
    </div>
  )
}
