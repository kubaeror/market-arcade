import { useEffect, useId, useMemo, useRef, useState } from 'react'
import { createPortal } from 'react-dom'
import { useNavigate } from 'react-router-dom'
import {
  ArrowRight,
  Contact,
  CornerDownLeft,
  Gift,
  Package,
  Repeat,
  Search,
  TerminalSquare,
} from 'lucide-react'

import { contactsApi } from '../../api/endpoints'
import { marketApi } from '../../api/endpoints'
import type { MarketItemSummary } from '../../api/types'
import { useQuery } from '@tanstack/react-query'
import { queryKeys } from '../../api/queryKeys'
import { useDebouncedValue } from '../../hooks/useDebouncedValue'
import { useResetOnChange } from '../../hooks/useResetOnChange'
import { cn } from '../../lib/cn'
import { formatUsd } from '../../lib/format'
import { itemDisplayName } from '../../lib/skuDisplay'
import { readJson, writeJson } from '../../lib/storage'
import { ALL_PAGE_SHORTCUTS } from './nav'
import { Skeleton } from '../ui/Skeleton'
import { useDialog } from '../ui/useDialog'

interface PaletteResult {
  id: string
  section: 'Recent' | 'Items' | 'Contacts' | 'Pages' | 'Actions'
  label: string
  sublabel: string
  to?: string
  action?: 'redeem'
  icon?: React.ReactNode
  image?: string
  sku?: string
}

interface RecentItem {
  sku: string
  label: string
}

const RECENT_KEY = 'vault_recent_items'
const MAX_RECENT = 6

const SHORTCUTS: Array<{ keys: string; action: string }> = [
  { keys: 'Ctrl / ⌘ K', action: 'Open or close the command palette' },
  { keys: '↑ / ↓', action: 'Move through results' },
  { keys: 'Enter', action: 'Open the selected result' },
  { keys: 'Esc', action: 'Close palette or dialogs' },
]

export function CommandPalette({
  open,
  onClose,
  onRedeem,
}: {
  open: boolean
  onClose: () => void
  onRedeem: () => void
}) {
  const [query, setQuery] = useState('')
  const [activeIndex, setActiveIndex] = useState(0)
  const [recent, setRecent] = useState<RecentItem[]>([])
  const [showShortcuts, setShowShortcuts] = useState(false)
  const debounced = useDebouncedValue(query.trim(), 220)
  const panelRef = useRef<HTMLDivElement>(null)
  const inputRef = useRef<HTMLInputElement>(null)
  const listRef = useRef<HTMLDivElement>(null)
  const navigate = useNavigate()
  const listId = useId()
  useDialog(open, onClose, panelRef)

  useResetOnChange(open, () => {
    if (open) {
      setQuery('')
      setActiveIndex(0)
      setShowShortcuts(false)
      setRecent(readJson<RecentItem[]>(RECENT_KEY, []).slice(0, MAX_RECENT))
    }
  })
  useEffect(() => {
    if (!open) {
      return
    }
    const raf = window.requestAnimationFrame(() => inputRef.current?.focus())
    return () => window.cancelAnimationFrame(raf)
  }, [open])

  const itemsQuery = useQuery({
    queryKey: queryKeys.market.items({ search: debounced, per_page: 6, page: 1 }),
    queryFn: () => marketApi.items({ search: debounced, per_page: 6, page: 1 }),
    enabled: open && debounced.length > 0,
    staleTime: 15_000,
  })

  const contactsQuery = useQuery({
    queryKey: queryKeys.contacts,
    queryFn: () => contactsApi.list(),
    enabled: open,
    staleTime: 60_000,
  })

  const results = useMemo<PaletteResult[]>(() => {
    const needle = query.trim().toLowerCase()
    const list: PaletteResult[] = []
    if (needle.length === 0) {
      for (const entry of recent) {
        list.push({
          id: `recent_${entry.sku}`,
          section: 'Recent',
          label: itemDisplayName({ name: entry.label, sku: entry.sku }),
          sublabel: 'Recently viewed item',
          to: `/market/${encodeURIComponent(entry.sku)}`,
          sku: entry.sku,
          icon: <Package className="size-4" />,
        })
      }
    }
    if (needle.length > 0 && itemsQuery.data?.items) {
      for (const item of itemsQuery.data.items as MarketItemSummary[]) {
        list.push({
          id: `item_${item.sku}`,
          section: 'Items',
          label: itemDisplayName({ name: item.name, base_name: item.base_name, sku: item.sku }),
          sublabel: `${item.wear_name ?? item.category_name} · ${itemDisplayName({ name: item.name, base_name: item.base_name, sku: item.sku })} · ask ${item.best_ask_cents != null ? formatUsd(item.best_ask_cents) : '—'} · ref ${formatUsd(item.reference_price_cents)}`,
          to: `/market/${encodeURIComponent(item.sku)}`,
          image: `/images/${encodeURIComponent(item.image)}`,
          sku: item.sku,
        })
      }
    }
    if (needle.length > 0 && contactsQuery.data?.items) {
      for (const contact of contactsQuery.data.items
        .filter(
          (entry) =>
            entry.name.toLowerCase().includes(needle) ||
            entry.role.toLowerCase().includes(needle) ||
            entry.firm.toLowerCase().includes(needle),
        )
        .slice(0, 4)) {
        list.push({
          id: `contact_${contact.id}`,
          section: 'Contacts',
          label: `${contact.name}${contact.unlocked ? '' : ' · locked'}`,
          sublabel: `${contact.role} · ${contact.firm}`,
          to: `/network?contact=${encodeURIComponent(contact.id)}`,
          icon: <Contact className="size-4" />,
        })
      }
    }
    const pages = ALL_PAGE_SHORTCUTS.filter(
      (page) => needle.length === 0 || page.label.toLowerCase().includes(needle) || page.hint.toLowerCase().includes(needle),
    )
    for (const page of pages) {
      const Icon = page.icon
      list.push({
        id: `page_${page.to}`,
        section: 'Pages',
        label: page.label,
        sublabel: page.hint,
        to: page.to,
        icon: <Icon className="size-4" />,
      })
    }
    const actions: PaletteResult[] = [
      {
        id: 'action_redeem',
        section: 'Actions',
        label: 'Redeem code',
        sublabel: 'Credit Market or Vault Balance with a voucher',
        action: 'redeem',
        icon: <Gift className="size-4" />,
      },
      {
        id: 'action_switch',
        section: 'Actions',
        label: 'Switch profile',
        sublabel: 'Open the profile picker',
        to: '/profiles',
        icon: <Repeat className="size-4" />,
      },
      {
        id: 'action_operator',
        section: 'Actions',
        label: 'Control Center',
        sublabel: 'Operator tools (requires operator key)',
        to: '/operator',
        icon: <TerminalSquare className="size-4" />,
      },
      {
        id: 'action_tape',
        section: 'Actions',
        label: 'Open Global Tape',
        sublabel: 'Public prints, filters and replay links',
        to: '/news?tab=tape',
        icon: <Package className="size-4" />,
      },
    ]
    if (needle.length === 0) {
      list.push(...actions)
    } else {
      list.push(
        ...actions.filter(
          (action) =>
            action.label.toLowerCase().includes(needle) || action.sublabel.toLowerCase().includes(needle),
        ),
      )
    }
    return list
  }, [query, itemsQuery.data, contactsQuery.data, recent])

  const safeActiveIndex =
    results.length === 0 ? 0 : Math.min(activeIndex, results.length - 1)
  useEffect(() => {
    const node = listRef.current?.querySelector<HTMLElement>(`[data-index="${safeActiveIndex}"]`)
    node?.scrollIntoView({ block: 'nearest' })
  }, [safeActiveIndex])

  if (!open) {
    return null
  }

  const select = (result: PaletteResult | undefined) => {
    if (!result) {
      return
    }
    if (result.sku) {
      const next = [
        { sku: result.sku, label: result.label },
        ...recent.filter((entry) => entry.sku !== result.sku),
      ].slice(0, MAX_RECENT)
      writeJson(RECENT_KEY, next)
      setRecent(next)
    }
    onClose()
    if (result.action === 'redeem') {
      onRedeem()
      return
    }
    if (result.to) {
      navigate(result.to)
    }
  }

  const grouped = results.reduce<Record<string, Array<{ result: PaletteResult; index: number }>>>(
    (acc, result, index) => {
      const key = result.section
      acc[key] = acc[key] ?? []
      acc[key].push({ result, index })
      return acc
    },
    {},
  )
  const sectionOrder: PaletteResult['section'][] = ['Recent', 'Items', 'Contacts', 'Pages', 'Actions']

  return createPortal(
    <div className="fixed inset-0 z-50 flex items-start justify-center px-3 pt-[8vh] sm:px-4">
      <div
        className="absolute inset-0 animate-fade-in bg-black/70 backdrop-blur-sm"
        onClick={onClose}
        aria-hidden
      />
      <div
        ref={panelRef}
        role="dialog"
        aria-modal="true"
        aria-label="Command palette"
        tabIndex={-1}
        className="relative z-10 flex max-h-[76vh] w-full max-w-2xl animate-slide-up flex-col overflow-hidden rounded-panel border border-line-strong bg-surface shadow-pop outline-none"
      >
        <div className="flex items-center gap-3 border-b border-line px-4">
          <Search className="size-4 shrink-0 text-lavender-dim" aria-hidden />
          <input
            ref={inputRef}
            data-autofocus
            type="text"
            value={query}
            onChange={(event) => {
                setQuery(event.target.value)
                setActiveIndex(0)
              }}
            onKeyDown={(event) => {
              if (event.key === 'ArrowDown') {
                event.preventDefault()
                if (results.length > 0) {
                  setActiveIndex((safeActiveIndex + 1) % results.length)
                }
              } else if (event.key === 'ArrowUp') {
                event.preventDefault()
                if (results.length > 0) {
                  setActiveIndex((safeActiveIndex - 1 + results.length) % results.length)
                }
              } else if (event.key === 'Enter') {
                event.preventDefault()
                select(results[safeActiveIndex])
              }
            }}
            placeholder="Search skins, cases, contacts or jump to a page…"
            aria-label="Command palette search"
            role="combobox"
            aria-expanded="true"
            aria-controls={listId}
            aria-activedescendant={results[safeActiveIndex] ? `palette-${results[safeActiveIndex].id}` : undefined}
            className="h-14 flex-1 bg-transparent text-sm text-text outline-none placeholder:text-text3"
          />
          <kbd className="num hidden rounded border border-line bg-raised px-1.5 py-0.5 text-[10px] text-text3 sm:inline">
            ESC
          </kbd>
        </div>

        <div ref={listRef} id={listId} role="listbox" className="min-h-0 flex-1 overflow-y-auto p-2">
          {query.trim().length > 0 && itemsQuery.isFetching && results.length === 0 ? (
            <div className="space-y-2 p-2">
              <Skeleton className="h-10 w-full" />
              <Skeleton className="h-10 w-full" />
              <Skeleton className="h-10 w-full" />
            </div>
          ) : results.length === 0 ? (
            <div className="px-4 py-10 text-center text-xs text-text3">
              No matches for <span className="text-text2">“{query.trim()}”</span>. Try a skin name,
              case, contact or page.
            </div>
          ) : (
            sectionOrder.map((section) => {
              const entries = grouped[section]
              if (!entries || entries.length === 0) {
                return null
              }
              return (
                <div key={section} className="mb-2">
                  <p className="micro-label px-2.5 py-1.5 text-text3">{section}</p>
                  {entries.map(({ result, index }) => (
                    <button
                      key={result.id}
                      id={`palette-${result.id}`}
                      data-index={index}
                      role="option"
                      aria-selected={index === safeActiveIndex}
                      type="button"
                      onMouseEnter={() => setActiveIndex(index)}
                      onClick={() => select(result)}
                      className={cn(
                        'flex w-full items-center gap-3 rounded-control px-2.5 py-2 text-left transition-colors',
                        index === safeActiveIndex ? 'bg-purple/10 text-text' : 'text-text2 hover:bg-white/5',
                      )}
                    >
                      <span className="flex size-8 shrink-0 items-center justify-center overflow-hidden rounded-lg border border-line bg-raised/70 text-text2">
                        {result.image ? (
                          <img
                            src={result.image}
                            alt=""
                            className="size-full object-contain p-0.5"
                            loading="lazy"
                            onError={(event) => {
                              event.currentTarget.style.display = 'none'
                            }}
                          />
                        ) : (
                          result.icon
                        )}
                      </span>
                      <span className="min-w-0 flex-1">
                        <span className="block truncate font-display text-xs font-semibold">
                          {result.label}
                        </span>
                        <span className="block truncate text-[11px] text-text3">{result.sublabel}</span>
                      </span>
                      {index === safeActiveIndex && (
                        <CornerDownLeft className="size-3.5 shrink-0 text-lavender-dim" aria-hidden />
                      )}
                    </button>
                  ))}
                </div>
              )
            })
          )}
        </div>

        {showShortcuts && (
          <div
            className="border-t border-line bg-bg/70 px-4 py-2.5"
            aria-label="Keyboard shortcuts"
          >
            <p className="micro-label mb-1.5 text-text3">Shortcuts cheat-sheet</p>
            <ul className="grid gap-1 text-[10px] text-text2 sm:grid-cols-2">
              {SHORTCUTS.map((entry) => (
                <li key={entry.keys} className="flex items-center justify-between gap-2">
                  <span className="flex items-center gap-2">
                    <kbd className="num rounded border border-line bg-raised px-1 py-0.5 text-text3">
                      {entry.keys}
                    </kbd>
                    {entry.action}
                  </span>
                </li>
              ))}
            </ul>
          </div>
        )}

        <div className="flex items-center justify-between border-t border-line bg-raised/35 px-4 py-2 text-[10px] text-text3">
          <span className="flex items-center gap-2">
            <kbd className="num rounded border border-line bg-raised px-1">↑↓</kbd> navigate
            <kbd className="num rounded border border-line bg-raised px-1">↵</kbd> open
          </span>
          <span className="flex items-center gap-2">
            <button
              type="button"
              aria-expanded={showShortcuts}
              onClick={() => setShowShortcuts((value) => !value)}
              className="rounded border border-line bg-raised px-1.5 py-0.5 text-[10px] text-text2 transition-colors hover:text-text"
            >
              Shortcuts
            </button>
            <span className="inline-flex items-center gap-1">
              Live catalog search <ArrowRight className="size-3" aria-hidden />
            </span>
          </span>
        </div>
      </div>
    </div>,
    document.body,
  )
}
