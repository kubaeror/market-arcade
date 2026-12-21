import { useEffect, useMemo, useState } from 'react'
import { Link } from 'react-router-dom'
import {
  AlertTriangle,
  Briefcase,
  Check,
  Eye,
  ExternalLink,
  RotateCcw,
  Save,
  Sparkles,
} from 'lucide-react'

import { errorMessage, isApiError } from '../../api/client'
import type {
  InventoryItem,
  OfficeCatalogItemView,
  OfficeCatalogView,
  OfficeDisplayItem,
  OfficeDisplayView,
  OfficeGuestNote,
  OfficeLayout,
  OfficeSlots,
  OfficeThemeView,
} from '../../api/types'
import {
  useOffice,
  useRefreshOfficeGuestbook,
  useSaveOfficeLayout,
} from '../../hooks/officeQueries'
import { useInventory, useMe } from '../../hooks/queries'
import { useSkuLookup } from '../../hooks/useSkuLookup'
import {
  applyThemeToLayout,
  clearSlot,
  layoutsEqual,
  normalizeOfficeLayout,
  officeLayoutFromView,
  placeDecorAt,
  placeDisplayAt,
  placeFurniture,
  placeTrophyAt,
  type FurnitureSlot,
  type OfficeSlotRef,
} from '../../lib/office'
import { OfficeGuestbook } from '../../components/office/OfficeGuestbook'
import {
  OfficeSidebar,
  type OfficeSidebarTab,
} from '../../components/office/OfficeSidebar'
import {
  OfficeScene,
  furnitureSlotEntries,
  themeSwatchStyle,
} from '../../components/office/OfficeScene'
import { Badge } from '../../components/ui/Badge'
import { Button, buttonClasses } from '../../components/ui/Button'
import { Modal } from '../../components/ui/Modal'
import { Skeleton, SkeletonRows } from '../../components/ui/Skeleton'
import { ErrorState } from '../../components/ui/States'
import { useToast } from '../../components/ui/ToastContext'

function layoutCounts(slots: OfficeSlots): { wall: number; floor: number; display: number } {
  return { wall: slots.wall, floor: slots.desk_floor, display: slots.display }
}

function firstEmptySlot<T>(slots: Array<T | null>): number {
  const index = slots.findIndex((slot) => slot == null)
  return index >= 0 ? index : 0
}

function officeErrorInfo(error: unknown): { title: string; guidance: string } | null {
  if (!isApiError(error)) {
    return null
  }
  switch (error.code) {
    case 'office_item_locked':
      return {
        title: 'Office item locked',
        guidance: `That catalog item is not unlocked for this profile${typeof error.details.item_id === 'string' ? ` (${error.details.item_id})` : ''}. Unlock it through paths, achievements, contacts, campaign chapters or league divisions first.`,
      }
    case 'office_item_not_owned':
      return {
        title: 'Displayed item not owned',
        guidance:
          'One showcase slot references an inventory item you no longer own (it may have been sold). Clear that showcase slot and save again.',
      }
    case 'invalid_office_layout':
      return {
        title: 'Invalid office layout',
        guidance:
          'A slot references an unknown theme, furniture piece or decor item for its slot. Reset changes or reselect the item.',
      }
    default:
      return {
        title: 'Could not save layout',
        guidance: errorMessage(error),
      }
  }
}

function describeSlot(
  slot: OfficeSlotRef | null,
  catalog: OfficeCatalogView | undefined,
  layout: OfficeLayout | null,
): string {
  if (!slot) {
    return 'No slot selected'
  }
  switch (slot.kind) {
    case 'theme':
      return 'Theme'
    case 'furniture': {
      const itemId = layout?.furniture[slot.slot]
      const name = catalog?.furniture.find((item) => item.id === itemId)?.name
      return `${slot.slot[0].toUpperCase()}${slot.slot.slice(1)} · ${name ?? 'default'}`
    }
    case 'wall': {
      const id = layout?.wall[slot.index] ?? null
      const name = catalog?.decor.find((item) => item.id === id)?.name ?? 'empty'
      return `Wall ${slot.index + 1} · ${name}`
    }
    case 'floor': {
      const id = layout?.floor[slot.index] ?? null
      const name = catalog?.decor.find((item) => item.id === id)?.name ?? 'empty'
      return `Floor ${slot.index + 1} · ${name}`
    }
    case 'trophy': {
      const id = layout?.trophies[slot.index] ?? null
      const name = catalog?.decor.find((item) => item.id === id)?.name ?? 'empty'
      return `Trophy ${slot.index + 1} · ${name}`
    }
    case 'display': {
      const id = layout?.display[slot.index] ?? null
      return `Showcase ${slot.index + 1} · ${id ? 'item' : 'empty'}`
    }
    default:
      return 'Slot'
  }
}

export function OfficePage() {
  const officeQuery = useOffice(true)
  const inventoryQuery = useInventory(true)
  const meQuery = useMe(true)
  const saveMutation = useSaveOfficeLayout()
  const guestbookMutation = useRefreshOfficeGuestbook()
  const toast = useToast()

  const office = officeQuery.data?.office
  const catalog = office?.catalog
  const counts = useMemo(() => layoutCounts(catalog?.slots ?? { display: 12, wall: 4, desk_floor: 4 }), [catalog?.slots])
  const baseline = useMemo(
    () => (office ? normalizeOfficeLayout(officeLayoutFromView(office), counts) : null),
    [office, counts],
  )

  const [draft, setDraft] = useState<OfficeLayout | null>(null)
  const [draftProfile, setDraftProfile] = useState<string | null>(null)
  const [selectedSlot, setSelectedSlot] = useState<OfficeSlotRef | null>(null)
  const [sidebarTab, setSidebarTab] = useState<OfficeSidebarTab>('themes')
  const [previewOpen, setPreviewOpen] = useState(false)
  const [saveError, setSaveError] = useState<unknown>(null)

  const profileId = office?.profile_id
  useEffect(() => {
    if (profileId && draftProfile && draftProfile !== profileId) {
      setDraft(null)
      setDraftProfile(null)
      setSelectedSlot(null)
      setSaveError(null)
    }
  }, [profileId, draftProfile])

  const effectiveDraft =
    draft && draftProfile === profileId && profileId ? draft : baseline
  const dirty = Boolean(
    draft &&
      draftProfile === profileId &&
      baseline &&
      !layoutsEqual(normalizeOfficeLayout(draft, counts), baseline),
  )

  const inventoryItems = useMemo(
    () => inventoryQuery.data?.items ?? [],
    [inventoryQuery.data?.items],
  )
  const inventoryByKey = useMemo(() => {
    const map = new Map<string, InventoryItem>()
    for (const item of inventoryItems) {
      map.set(item.id, item)
      if (item.instance_id) map.set(item.instance_id, item)
      if (item.stack_id) map.set(item.stack_id, item)
    }
    return map
  }, [inventoryItems])

  const savedDisplayBySlot = useMemo(
    () => new Map((office?.display_items ?? []).map((item) => [item.slot_index, item])),
    [office?.display_items],
  )

  const displayItems = useMemo<OfficeDisplayView[]>(() => {
    if (!effectiveDraft) {
      return []
    }
    const out: OfficeDisplayView[] = []
    effectiveDraft.display.forEach((item, index) => {
      if (!item) {
        return
      }
      const inv = inventoryByKey.get(item.id)
      if (inv) {
        out.push({
          slot_index: index,
          kind: item.kind,
          id: item.id,
          sku: inv.sku,
          name: inv.name,
          category: inv.category_name,
          stickers: inv.stickers.length,
        })
        return
      }
      const saved = savedDisplayBySlot.get(index)
      if (saved && saved.id === item.id) {
        out.push(saved)
        return
      }
      out.push({
        slot_index: index,
        kind: item.kind,
        id: item.id,
        sku: item.sku,
        name: item.sku || 'Showcase item',
        category: null,
        stickers: 0,
      })
    })
    return out
  }, [effectiveDraft, inventoryByKey, savedDisplayBySlot])
  const displaySkus = useMemo(
    () => [...new Set(displayItems.map((item) => item.sku).filter(Boolean))],
    [displayItems],
  )
  const skuLookup = useSkuLookup(displaySkus)

  const resolveDisplayImage = (view: OfficeDisplayView): string | undefined => {
    const inv = inventoryByKey.get(view.id)
    if (inv?.image) {
      return inv.image
    }
    return skuLookup.get(view.sku)?.image
  }

  const updateDraft = (updater: (layout: OfficeLayout) => OfficeLayout) => {
    if (!effectiveDraft || !profileId) {
      return
    }
    setDraftProfile(profileId)
    setDraft(updater(effectiveDraft))
    setSaveError(null)
  }

  const handleSelectSlot = (slot: OfficeSlotRef | null) => {
    setSelectedSlot(slot)
    if (!slot) return
    if (slot.kind === 'furniture') setSidebarTab('furniture')
    else if (slot.kind === 'wall' || slot.kind === 'floor') setSidebarTab('decor')
    else if (slot.kind === 'trophy' || slot.kind === 'display') setSidebarTab('showcase')
  }

  const handleTheme = (themeId: string) => {
    const theme = catalog?.themes.find((entry) => entry.id === themeId)
    if (!theme?.unlocked) {
      return
    }
    updateDraft((layout) => applyThemeToLayout(layout, themeId))
  }

  const handleFurniture = (item: OfficeCatalogItemView) => {
    if (!item.unlocked) return
    updateDraft((layout) => placeFurniture(layout, item))
    setSelectedSlot({ kind: 'furniture', slot: item.slot as FurnitureSlot })
  }

  const handleDecor = (item: OfficeCatalogItemView) => {
    if (!item.unlocked || !effectiveDraft) return
    if (item.slot !== 'wall' && item.slot !== 'floor') return
    const kind = item.slot
    const slots = effectiveDraft[kind]
    const index =
      selectedSlot?.kind === kind
        ? Math.min(selectedSlot.index, slots.length - 1)
        : firstEmptySlot(slots)
    updateDraft((layout) => placeDecorAt(layout, kind, index, item.id))
    setSelectedSlot({ kind, index })
  }

  const handleTrophy = (item: OfficeCatalogItemView) => {
    if (!item.unlocked || !effectiveDraft) return
    const index =
      selectedSlot?.kind === 'trophy'
        ? Math.min(selectedSlot.index, effectiveDraft.trophies.length - 1)
        : firstEmptySlot(effectiveDraft.trophies)
    updateDraft((layout) => placeTrophyAt(layout, index, item.id))
    setSelectedSlot({ kind: 'trophy', index })
  }

  const handleShowcaseItem = (item: InventoryItem) => {
    if (!effectiveDraft) return
    const index =
      selectedSlot?.kind === 'display'
        ? Math.min(selectedSlot.index, effectiveDraft.display.length - 1)
        : firstEmptySlot(effectiveDraft.display)
    const kind = item.kind === 'stack' ? 'stack' : 'instance'
    const id =
      kind === 'stack'
        ? (item.stack_id ?? item.id)
        : (item.instance_id ?? item.id)
    const entry: OfficeDisplayItem = { kind, id, sku: item.sku }
    updateDraft((layout) => placeDisplayAt(layout, index, entry))
    setSelectedSlot({ kind: 'display', index })
  }

  const handleClearSlot = () => {
    if (!selectedSlot || selectedSlot.kind === 'theme' || !effectiveDraft) {
      return
    }
    updateDraft((layout) => clearSlot(layout, selectedSlot))
  }

  const handleReset = () => {
    setDraft(null)
    setDraftProfile(null)
    setSelectedSlot(null)
    setSaveError(null)
    toast.info('Unsaved office changes reverted to the saved layout.', 'Office reset')
  }

  const handleSave = () => {
    if (!effectiveDraft || !catalog || !profileId) {
      return
    }
    const payload = normalizeOfficeLayout(effectiveDraft, counts)
    saveMutation.mutate(payload, {
      onSuccess: (data) => {
        setDraftProfile(data.office.profile_id)
        setDraft(
          normalizeOfficeLayout(
            officeLayoutFromView(data.office),
            layoutCounts(data.office.catalog.slots),
          ),
        )
        setSaveError(null)
        toast.success('Office layout saved. Public visitors now see this layout.', 'Layout saved')
        void officeQuery.refetch()
      },
      onError: (err) => {
        setSaveError(err)
        const guidance = isApiError(err)
          ? officeErrorInfo(err)?.title
          : null
        toast.error(guidance ?? errorMessage(err), 'Could not save office')
      },
    })
  }

  const handleRefreshGuestbook = () => {
    if (guestbookMutation.isPending) return
    guestbookMutation.mutate(undefined, {
      onSuccess: (data) => {
        const count = data.new_notes.length
        toast.success(
          count > 0
            ? `${count} new guestbook note${count === 1 ? '' : 's'} left by contacts and rivals.`
            : 'No new notes this time — try again later.',
          'Guestbook refreshed',
        )
        void officeQuery.refetch()
      },
      onError: (err) => toast.error(errorMessage(err), 'Could not refresh guestbook'),
    })
  }

  if (officeQuery.isLoading && !office) {
    return (
      <div className="mx-auto max-w-[1400px] space-y-4 px-4 py-5 lg:px-6">
        <div className="panel-surface h-36 animate-pulse" />
        <div className="grid gap-4 xl:grid-cols-[minmax(0,1fr)_420px]">
          <Skeleton className="aspect-[16/9] w-full rounded-panel" />
          <div className="panel-surface p-4">
            <SkeletonRows rows={8} />
          </div>
        </div>
      </div>
    )
  }
  if (officeQuery.isError && !office) {
    return (
      <div className="mx-auto max-w-3xl px-4 py-10 lg:px-6">
        <ErrorState
          error={officeQuery.error}
          title="Office unavailable"
          onRetry={() => void officeQuery.refetch()}
        />
      </div>
    )
  }
  if (!office || !catalog || !effectiveDraft) {
    return (
      <div className="mx-auto max-w-3xl px-4 py-10 lg:px-6">
        <ErrorState
          error={new Error('Office data unavailable')}
          onRetry={() => void officeQuery.refetch()}
        />
      </div>
    )
  }

  const theme: OfficeThemeView | undefined = catalog.themes.find(
    (entry) => entry.id === effectiveDraft.theme,
  )
  const errorInfo = officeErrorInfo(saveError)
  const guestbookNotes: OfficeGuestNote[] = office.guestbook
  const me = meQuery.data
  const slotLabel = describeSlot(selectedSlot, catalog, effectiveDraft)
  const furnitureEntries = furnitureSlotEntries(effectiveDraft, catalog)

  return (
    <div className="mx-auto max-w-[1400px] space-y-4 px-4 py-4 lg:px-6 lg:py-5">
      <section className="relative overflow-hidden rounded-panel border border-line bg-surface shadow-card">
        <div
          aria-hidden
          className="pointer-events-none absolute inset-0"
          style={{
            background:
              'radial-gradient(60% 120% at 4% 0%, rgba(245,196,81,0.14), transparent 58%), radial-gradient(50% 110% at 96% 0%, rgba(124,92,191,0.12), transparent 62%), linear-gradient(125deg, #12171f 0%, #0d1117 62%, #12171f 100%)',
          }}
        />
        <div className="relative flex flex-wrap items-start justify-between gap-4 p-4 lg:p-5">
          <div className="flex items-start gap-3.5">
            <span className="flex size-11 shrink-0 items-center justify-center rounded-2xl border border-gold/35 bg-gold/10 text-gold shadow-[0_0_28px_-10px_rgba(245,196,81,0.8)]">
              <Briefcase className="size-5" aria-hidden />
            </span>
            <div>
              <p className="micro-label text-gold/80">Trader HQ · Office</p>
              <h1 className="mt-1 font-display text-xl font-bold tracking-tight text-text sm:text-2xl">
                {office.profile_id ? `${me?.name ?? 'Your'}'s private office` : 'Your private office'}
              </h1>
              <p className="mt-1 max-w-2xl text-xs leading-relaxed text-text2">
                Decorate a layered room with themes, furniture, wall and floor decor, trophies and
                showcased items from your inventory. Purely cosmetic — zero effect on markets,
                valuation, MIB, leagues or progression.
              </p>
              <div className="mt-2 flex flex-wrap items-center gap-1.5">
                <Badge tone="gold">{theme?.name ?? effectiveDraft.theme}</Badge>
                <Badge tone="neutral">{office.visits} visit{office.visits === 1 ? '' : 's'}</Badge>
                <Badge tone="profit">Cosmetic only</Badge>
                {dirty ? (
                  <Badge tone="warn" dot>
                    Unsaved changes
                  </Badge>
                ) : (
                  <Badge tone="neutral" className="gap-1">
                    <Check className="size-3" aria-hidden /> Saved layout
                  </Badge>
                )}
              </div>
            </div>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <Button
              variant="primary"
              size="sm"
              onClick={handleSave}
              loading={saveMutation.isPending}
              disabled={!dirty || saveMutation.isPending}
              leftIcon={<Save className="size-3.5" />}
            >
              Save layout
            </Button>
            <Button
              variant="secondary"
              size="sm"
              onClick={handleReset}
              disabled={!dirty || saveMutation.isPending}
              leftIcon={<RotateCcw className="size-3.5" />}
            >
              Reset
            </Button>
            <Button
              variant="secondary"
              size="sm"
              onClick={() => setPreviewOpen(true)}
              leftIcon={<Eye className="size-3.5" />}
            >
              Preview public view
            </Button>
            <Link
              to={`/office/public/${encodeURIComponent(office.profile_id)}`}
              className={buttonClasses('ghost', 'sm')}
            >
              <ExternalLink className="size-3.5" aria-hidden /> Visit public page
            </Link>
          </div>
        </div>
      </section>

      {saveError != null && (
        <div
          role="alert"
          className="flex items-start gap-2.5 rounded-panel border border-loss/30 bg-loss/8 px-4 py-3 text-xs"
        >
          <AlertTriangle className="mt-0.5 size-4 shrink-0 text-loss" aria-hidden />
          <div>
            <p className="font-display font-semibold text-loss">
              {errorInfo?.title ?? 'Could not save office'}
            </p>
            <p className="mt-0.5 leading-relaxed text-text2">
              {errorInfo?.guidance ?? errorMessage(saveError)}
            </p>
          </div>
        </div>
      )}

      <div className="grid gap-4 xl:grid-cols-[minmax(0,1fr)_420px] xl:items-start">
        <div className="min-w-0 space-y-4">
          <div className="panel-surface p-3">
            <OfficeScene
              layout={effectiveDraft}
              catalog={catalog}
              displayItems={displayItems}
              resolveDisplayImage={resolveDisplayImage}
              editable
              selectedSlot={selectedSlot}
              onSelectSlot={handleSelectSlot}
            />
            <div className="mt-2.5 flex flex-wrap items-center justify-between gap-2 px-1 text-[10px] text-text3">
              <span>
                Click any slot (wall frame, floor piece, furniture, trophy or showcase case) to
                select it, then pick an item in the editor. Keyboard: Tab to slots, Enter/Space to
                select.
              </span>
              <span className="num">{displayItems.length} showcased item{displayItems.length === 1 ? '' : 's'}</span>
            </div>
          </div>

          {/* Mobile / simplified layout list */}
          <section className="panel-surface overflow-hidden xl:hidden">
            <header className="border-b border-line px-4 py-3">
              <h2 className="font-display text-sm font-semibold text-text">Room contents</h2>
              <p className="text-[11px] text-text3">
                Simplified list of your current office layout — edit with the picker below.
              </p>
            </header>
            <div className="grid gap-3 p-4 text-xs sm:grid-cols-2">
              <div>
                <p className="mb-1 text-[10px] tracking-wide text-text3 uppercase">Theme</p>
                <div className="flex items-center gap-2 rounded-lg border border-line bg-bg/40 px-2.5 py-1.5">
                  <span
                    aria-hidden
                    className="size-5 rounded-md border border-white/10"
                    style={themeSwatchStyle(theme)}
                  />
                  <span className="font-medium text-text">{theme?.name ?? effectiveDraft.theme}</span>
                </div>
              </div>
              <div>
                <p className="mb-1 text-[10px] tracking-wide text-text3 uppercase">Furniture</p>
                <ul className="space-y-1">
                  {furnitureEntries.map((entry) => (
                    <li key={entry.slot} className="flex items-center gap-2 text-[11px]">
                      <span
                        aria-hidden
                        className="size-2.5 rounded-full"
                        style={{ backgroundColor: entry.color }}
                      />
                      <span className="text-text3 capitalize">{entry.label}:</span>
                      <span className="text-text2">{entry.itemName}</span>
                    </li>
                  ))}
                </ul>
              </div>
              <div>
                <p className="mb-1 text-[10px] tracking-wide text-text3 uppercase">Wall &amp; floor decor</p>
                <ul className="space-y-1 text-[11px] text-text2">
                  {effectiveDraft.wall.map((id, index) => (
                    <li key={`m-wall-${index}`}>
                      Wall {index + 1}:{' '}
                      <span className="text-text3">
                        {catalog.decor.find((item) => item.id === id)?.name ?? 'Empty'}
                      </span>
                    </li>
                  ))}
                  {effectiveDraft.floor.map((id, index) => (
                    <li key={`m-floor-${index}`}>
                      Floor {index + 1}:{' '}
                      <span className="text-text3">
                        {catalog.decor.find((item) => item.id === id)?.name ?? 'Empty'}
                      </span>
                    </li>
                  ))}
                </ul>
              </div>
              <div>
                <p className="mb-1 text-[10px] tracking-wide text-text3 uppercase">Trophies</p>
                <ul className="space-y-1 text-[11px] text-text2">
                  {effectiveDraft.trophies.map((id, index) =>
                    id ? (
                      <li key={`m-trophy-${index}`}>
                        Trophy {index + 1}:{' '}
                        <span className="text-text3">
                          {catalog.decor.find((item) => item.id === id)?.name ?? id}
                        </span>
                      </li>
                    ) : null,
                  )}
                  {effectiveDraft.trophies.every((id) => !id) && (
                    <li className="text-text3">No trophies placed yet.</li>
                  )}
                </ul>
                <p className="mt-2 mb-1 text-[10px] tracking-wide text-text3 uppercase">Showcase</p>
                <ul className="space-y-1 text-[11px] text-text2">
                  {displayItems.length === 0 ? (
                    <li className="text-text3">No items on display yet.</li>
                  ) : (
                    displayItems.map((item) => (
                      <li key={`m-display-${item.slot_index}`}>
                        Slot {item.slot_index + 1}: <span className="text-text3">{item.name}</span>
                      </li>
                    ))
                  )}
                </ul>
              </div>
            </div>
          </section>

          <div className="flex flex-wrap items-center gap-2 rounded-card border border-line/70 bg-surface/60 px-3.5 py-2.5 text-[11px] text-text3">
            <Sparkles className="size-3.5 text-gold" aria-hidden />
            {displayItems.length === 0
              ? 'Your showcase is empty — place a trophy or an inventory item in the Trophies & Showcase tab to bring the office to life.'
              : `${displayItems.length} item${displayItems.length === 1 ? '' : 's'} on display. Selling or trading an item empties its showcase slot automatically.`}
          </div>
        </div>

        <div className="min-w-0 space-y-4">
          <div className="xl:sticky xl:top-24 xl:space-y-4">
            <OfficeSidebar
              catalog={catalog}
              layout={effectiveDraft}
              tab={sidebarTab}
              onTabChange={setSidebarTab}
              selectedSlot={selectedSlot}
              onSelectSlot={setSelectedSlot}
              selectedSlotLabel={slotLabel}
              onTheme={handleTheme}
              onFurniture={handleFurniture}
              onDecor={handleDecor}
              onTrophy={handleTrophy}
              onShowcaseItem={handleShowcaseItem}
              onClearSlot={handleClearSlot}
              inventoryItems={inventoryItems}
            />
          </div>
          <OfficeGuestbook
            notes={guestbookNotes}
            visits={office.visits}
            lastRefreshMs={office.last_refresh_ms}
            onRefresh={handleRefreshGuestbook}
            refreshing={guestbookMutation.isPending}
          />
        </div>
      </div>

      <Modal
        open={previewOpen}
        onClose={() => setPreviewOpen(false)}
        title="Public office preview"
        description="Read-only preview of the current draft. Visitors only see the saved layout, public guestbook notes and visit count — never balances or private inventory."
        size="xl"
        footer={
          <>
            <Button variant="ghost" onClick={() => setPreviewOpen(false)}>
              Close
            </Button>
            <Button
              variant="secondary"
              onClick={handleSave}
              disabled={!dirty || saveMutation.isPending}
              leftIcon={<Save className="size-3.5" />}
            >
              Save layout
            </Button>
            <Link
              to={`/office/public/${encodeURIComponent(office.profile_id)}`}
              onClick={() => setPreviewOpen(false)}
              className={buttonClasses('primary', 'md')}
            >
              <ExternalLink className="size-4" aria-hidden /> Open public page
            </Link>
          </>
        }
      >
        <div className="space-y-3">
          {dirty && (
            <p className="rounded-card border border-warn/30 bg-warn/8 px-3 py-2 text-[11px] text-warn">
              You have unsaved changes. The public page reflects the saved layout until you press
              Save layout.
            </p>
          )}
          <OfficeScene
            layout={effectiveDraft}
            catalog={catalog}
            displayItems={displayItems}
            resolveDisplayImage={resolveDisplayImage}
          />
          <p className="text-[11px] text-text3">
            Public profile: <span className="text-text2">{me?.name ?? 'This profile'}</span> ·
            Theme: <span className="text-text2">{theme?.name ?? effectiveDraft.theme}</span> ·
            Signatures hidden until saved.
          </p>
        </div>
      </Modal>
    </div>
  )
}
