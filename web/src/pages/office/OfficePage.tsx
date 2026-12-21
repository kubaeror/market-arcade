import { useEffect, useMemo, useState } from 'react'
import { AlertTriangle, Sparkles } from 'lucide-react'

import { errorMessage, isApiError } from '../../api/client'
import type {
  InventoryItem,
  OfficeCatalogItemView,
  OfficeDisplayItem,
  OfficeDisplayView,
  OfficeGuestNote,
  OfficeLayout,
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
import { OfficeScene } from '../../components/office/OfficeScene'
import { OfficeHero } from '../../components/office/OfficeHero'
import { OfficeMobileSummary } from '../../components/office/OfficeMobileSummary'
import { OfficePreviewModal } from '../../components/office/OfficePreviewModal'
import {
  describeSlot,
  firstEmptySlot,
  layoutCounts,
  officeErrorInfo,
} from '../../components/office/officePageHelpers'
import { Skeleton, SkeletonRows } from '../../components/ui/Skeleton'
import { ErrorState } from '../../components/ui/States'
import { useToast } from '../../components/ui/ToastContext'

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

  return (
    <div className="mx-auto max-w-[1400px] space-y-4 px-4 py-4 lg:px-6 lg:py-5">
      <OfficeHero
        profileId={office.profile_id}
        profileName={me?.name}
        themeName={theme?.name ?? effectiveDraft.theme}
        visits={office.visits}
        dirty={dirty}
        saving={saveMutation.isPending}
        onSave={handleSave}
        onReset={handleReset}
        onPreview={() => setPreviewOpen(true)}
      />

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

          <OfficeMobileSummary
            layout={effectiveDraft}
            catalog={catalog}
            theme={theme}
            displayItems={displayItems}
          />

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

      <OfficePreviewModal
        open={previewOpen}
        onClose={() => setPreviewOpen(false)}
        onSave={handleSave}
        dirty={dirty}
        saving={saveMutation.isPending}
        profileId={office.profile_id}
        profileName={me?.name}
        theme={theme}
        layout={effectiveDraft}
        catalog={catalog}
        displayItems={displayItems}
        resolveDisplayImage={resolveDisplayImage}
      />
    </div>
  )
}
