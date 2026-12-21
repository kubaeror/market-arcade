import { ChevronDown } from 'lucide-react'
import type { SelectHTMLAttributes } from 'react'

import { cn } from '../../lib/cn'

export interface SelectOption {
  value: string
  label: string
  disabled?: boolean
}

export interface SelectProps extends Omit<SelectHTMLAttributes<HTMLSelectElement>, 'onChange' | 'size'> {
  value: string
  onChange: (value: string) => void
  options: SelectOption[]
  placeholder?: string
  size?: 'sm' | 'md'
  containerClassName?: string
}

/** Styled native select (full keyboard/mobile accessibility). */
export function Select({
  value,
  onChange,
  options,
  placeholder,
  size = 'md',
  className,
  containerClassName,
  ...rest
}: SelectProps) {
  return (
    <div className={cn('relative', containerClassName)}>
      <select
        value={value}
        onChange={(event) => onChange(event.target.value)}
        className={cn(
          'w-full appearance-none rounded-control border border-line bg-bg/70 pr-8 pl-3 text-text outline-none transition-colors focus:border-purple/60',
          size === 'sm' ? 'h-8 text-xs' : 'h-10 text-sm',
          className,
        )}
        {...rest}
      >
        {placeholder && <option value="">{placeholder}</option>}
        {options.map((option) => (
          <option key={option.value} value={option.value} disabled={option.disabled}>
            {option.label}
          </option>
        ))}
      </select>
      <ChevronDown
        className="pointer-events-none absolute top-1/2 right-2.5 size-3.5 -translate-y-1/2 text-text3"
        aria-hidden
      />
    </div>
  )
}
