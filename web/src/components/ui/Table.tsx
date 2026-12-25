import type { HTMLAttributes, TableHTMLAttributes } from 'react'

import { cn } from '../../lib/cn'

export function Table({
  className,
  wrapperClassName,
  compact = false,
  ...rest
}: TableHTMLAttributes<HTMLTableElement> & {
  wrapperClassName?: string
  /** Compact 11px table body copy for dense ticket/preview panels. */
  compact?: boolean
}) {
  return (
    // `relative` keeps a wide table's overflow scoped to this scroll container
    // (otherwise Chromium can widen the document scroll area at narrow widths).
    <div className={cn('relative w-full overflow-x-auto', wrapperClassName)}>
      <table
        className={cn(
          'w-full border-collapse text-left',
          compact ? 'text-micro' : 'text-xs',
          className,
        )}
        {...rest}
      />
    </div>
  )
}

export function THead({ className, ...rest }: HTMLAttributes<HTMLTableSectionElement>) {
  return (
    <thead
      className={cn(
        'border-b border-line text-micro tracking-[0.12em] text-text3 uppercase',
        className,
      )}
      {...rest}
    />
  )
}

export function TBody({ className, ...rest }: HTMLAttributes<HTMLTableSectionElement>) {
  return <tbody className={cn('divide-y divide-line/70', className)} {...rest} />
}

export function TR({ className, ...rest }: HTMLAttributes<HTMLTableRowElement>) {
  return <tr className={cn('transition-colors hover:bg-white/[0.025]', className)} {...rest} />
}

export function TH({ className, ...rest }: HTMLAttributes<HTMLTableCellElement>) {
  return (
    <th
      scope="col"
      className={cn('px-3 py-2 font-display font-semibold whitespace-nowrap', className)}
      {...rest}
    />
  )
}

export function TD({ className, ...rest }: HTMLAttributes<HTMLTableCellElement>) {
  return <td className={cn('px-3 py-2.5 align-middle', className)} {...rest} />
}
