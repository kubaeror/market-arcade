import { Search, X } from 'lucide-react'
import type { InputHTMLAttributes } from 'react'

import { cn } from '../../lib/cn'

export interface SearchInputProps extends Omit<InputHTMLAttributes<HTMLInputElement>, 'onChange'> {
  value: string
  onChange: (value: string) => void
  onClear?: () => void
  containerClassName?: string
  inputSize?: 'sm' | 'md'
}

export function SearchInput({
  value,
  onChange,
  onClear,
  placeholder = 'Search…',
  containerClassName,
  inputSize = 'md',
  className,
  ...rest
}: SearchInputProps) {
  return (
    <div
      className={cn(
        'relative flex items-center rounded-control border border-line bg-bg/70 transition-colors focus-within:border-purple/60',
        inputSize === 'sm' ? 'h-8' : 'h-10',
        containerClassName,
      )}
    >
      <Search className="pointer-events-none absolute left-3 size-4 text-text3" aria-hidden />
      <input
        type="search"
        value={value}
        onChange={(event) => onChange(event.target.value)}
        placeholder={placeholder}
        aria-label={rest['aria-label'] ?? placeholder}
        className={cn(
          'h-full w-full bg-transparent pr-8 pl-9 text-sm text-text outline-none placeholder:text-text3 [&::-webkit-search-cancel-button]:hidden',
          inputSize === 'sm' && 'text-xs',
          className,
        )}
        {...rest}
      />
      {value && (
        <button
          type="button"
          aria-label="Clear search"
          onClick={() => {
            onChange('')
            onClear?.()
          }}
          className="absolute right-2.5 rounded p-0.5 text-text3 hover:text-text"
        >
          <X className="size-3.5" />
        </button>
      )}
    </div>
  )
}
