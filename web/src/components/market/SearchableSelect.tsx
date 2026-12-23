import { useEffect, useId, useMemo, useRef, useState, type KeyboardEvent } from 'react'
import { Check, ChevronDown, X } from 'lucide-react'

import { cn } from '../../lib/cn'

export interface SearchableSelectOption {
  value: string
  label: string
  count?: number
}

export interface SearchableSelectProps {
  label: string
  value: string
  options: SearchableSelectOption[]
  onChange: (value: string) => void
  placeholder: string
  allLabel?: string
  testId?: string
}

function activeIndexFor(
  list: SearchableSelectOption[],
  selectedValue: string,
): number {
  const index = list.findIndex((option) => option.value === selectedValue)
  return index >= 0 ? index : 0
}

/**
 * Compact accessible searchable combobox used by the Market sticker taxonomy
 * filters. Options are populated from the server catalog facets (never
 * hardcoded); typing filters by display label or normalized tag id. While a
 * query is present the synthetic "All …" option is omitted so Enter selects
 * the first real match; no-match queries render an explicit empty row.
 */
export function SearchableSelect({
  label,
  value,
  options,
  onChange,
  placeholder,
  allLabel,
  testId,
}: SearchableSelectProps) {
  const [open, setOpen] = useState(false)
  const [query, setQuery] = useState('')
  const [activeIndex, setActiveIndex] = useState(0)
  const rootRef = useRef<HTMLDivElement>(null)
  const listId = useId()
  const selected = options.find((option) => option.value === value)
  const allOption = useMemo<SearchableSelectOption>(
    () => ({ value: '', label: allLabel ?? placeholder }),
    [allLabel, placeholder],
  )

  const filtered = useMemo(() => {
    const needle = query.trim().toLowerCase()
    if (!needle) {
      return [allOption, ...options]
    }
    return options.filter(
      (option) =>
        option.label.toLowerCase().includes(needle) ||
        option.value.toLowerCase().includes(needle),
    )
  }, [allOption, options, query])

  const displayValue = open ? query : (selected?.label ?? '')
  const safeActiveIndex =
    filtered.length === 0 ? 0 : Math.min(activeIndex, filtered.length - 1)

  useEffect(() => {
    if (!open) {
      return
    }
    const onPointerDown = (event: PointerEvent) => {
      if (rootRef.current && !rootRef.current.contains(event.target as Node)) {
        setOpen(false)
        setQuery('')
      }
    }
    document.addEventListener('pointerdown', onPointerDown)
    return () => document.removeEventListener('pointerdown', onPointerDown)
  }, [open])

  const close = () => {
    setOpen(false)
    setQuery('')
  }

  const openList = () => {
    setOpen(true)
    setQuery('')
    setActiveIndex(activeIndexFor([allOption, ...options], value))
  }

  const choose = (option: SearchableSelectOption | undefined) => {
    if (!option) {
      close()
      return
    }
    onChange(option.value)
    close()
  }

  const onKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.key === 'ArrowDown') {
      event.preventDefault()
      if (!open) {
        openList()
      } else {
        setActiveIndex((index) =>
          filtered.length === 0 ? 0 : (Math.min(index, filtered.length - 1) + 1) % filtered.length,
        )
      }
    } else if (event.key === 'ArrowUp') {
      event.preventDefault()
      if (!open) {
        openList()
      } else {
        setActiveIndex((index) =>
          filtered.length === 0
            ? 0
            : (Math.min(index, filtered.length - 1) - 1 + filtered.length) % filtered.length,
        )
      }
    } else if (event.key === 'Enter') {
      if (open && filtered[safeActiveIndex]) {
        event.preventDefault()
        choose(filtered[safeActiveIndex])
      }
    } else if (event.key === 'Escape') {
      event.preventDefault()
      close()
    }
  }

  return (
    <div
      ref={rootRef}
      className="relative"
      data-testid={testId}
      onBlur={(event) => {
        if (!event.currentTarget.contains(event.relatedTarget as Node | null)) {
          close()
        }
      }}
    >
      <div
        className={cn(
          'flex h-8 items-center rounded-control border border-line bg-bg/70 transition-colors focus-within:border-purple/60',
          open && 'border-purple/60',
        )}
      >
        <input
          type="text"
          role="combobox"
          aria-label={label}
          aria-expanded={open}
          aria-controls={listId}
          aria-autocomplete="list"
          aria-activedescendant={
            open && filtered[safeActiveIndex]
              ? `${listId}-option-${safeActiveIndex}`
              : undefined
          }
          autoComplete="off"
          spellCheck={false}
          value={displayValue}
          placeholder={selected?.label ?? placeholder}
          onFocus={openList}
          onClick={() => {
            if (!open) {
              openList()
            }
          }}
          onChange={(event) => {
            setOpen(true)
            setActiveIndex(0)
            setQuery(event.target.value)
          }}
          onKeyDown={onKeyDown}
          className="h-full min-w-0 flex-1 bg-transparent pl-3 text-xs text-text outline-none placeholder:text-text3"
        />
        {value ? (
          <button
            type="button"
            aria-label={`Clear ${label}`}
            onClick={() => {
              onChange('')
              close()
            }}
            className="mr-1.5 rounded p-1 text-text3 transition-colors hover:text-text"
          >
            <X className="size-3" aria-hidden />
          </button>
        ) : (
          <ChevronDown className="mr-2.5 size-3.5 shrink-0 text-text3" aria-hidden />
        )}
      </div>

      {open && (
        <div
          id={listId}
          role="listbox"
          aria-label={`${label} options`}
          className="absolute z-30 mt-1 max-h-56 w-full overflow-y-auto rounded-control border border-line-strong bg-surface p-1 shadow-pop"
        >
          {filtered.length === 0 ? (
            <p className="px-2.5 py-2 text-[11px] text-text3" role="presentation">
              No matches
            </p>
          ) : (
            filtered.map((option, index) => {
              const isSelected = option.value === value
              const isActive = index === safeActiveIndex
              return (
                <button
                  key={option.value || '__all__'}
                  id={`${listId}-option-${index}`}
                  type="button"
                  role="option"
                  tabIndex={-1}
                  aria-selected={isSelected}
                  onMouseEnter={() => setActiveIndex(index)}
                  onMouseDown={(event) => event.preventDefault()}
                  onClick={() => choose(option)}
                  className={cn(
                    'flex w-full items-center justify-between gap-2 rounded-md px-2.5 py-1.5 text-left text-xs transition-colors',
                    isActive ? 'bg-purple/15 text-text' : 'text-text2 hover:bg-white/5',
                    isSelected && 'font-semibold text-lavender',
                  )}
                >
                  <span className="min-w-0 truncate">{option.label}</span>
                  <span className="flex shrink-0 items-center gap-1.5">
                    {option.count != null && (
                      <span className="num text-[10px] text-text3">{option.count}</span>
                    )}
                    {isSelected && <Check className="size-3 text-lavender" aria-hidden />}
                  </span>
                </button>
              )
            })
          )}
        </div>
      )}
    </div>
  )
}
