import { useState } from 'react'
import { useQueryClient } from '@tanstack/react-query'
import { Lock, Pencil, Plus, Trash2 } from 'lucide-react'

import { errorMessage, isApiError } from '../../api/client'
import { inventoryApi } from '../../api/endpoints'
import type { InventoryLockerSummary } from '../../api/types'
import { LOCKER_COLORS, LOCKER_ICON_OPTIONS } from '../../lib/lockerIconOptions'
import { LockerIcon } from '../../lib/lockerIcons'
import { cn } from '../../lib/cn'
import { formatUsd } from '../../lib/format'
import { invalidateInventoryState } from '../../lib/invalidation'
import { Button } from '../ui/Button'
import { ConfirmDialog } from '../ui/ConfirmDialog'
import { InlineError } from '../ui/States'
import { Modal } from '../ui/Modal'
import { useToast } from '../ui/ToastContext'

interface LockerDraft {
  id: string | null
  name: string
  icon: string
  color: string
}

export function LockerSidebar({
  lockers,
  activeLockerId,
  onSelect,
}: {
  lockers: InventoryLockerSummary[]
  activeLockerId: string
  onSelect: (lockerId: string) => void
}) {
  const queryClient = useQueryClient()
  const toast = useToast()
  const [draft, setDraft] = useState<LockerDraft | null>(null)
  const [draftError, setDraftError] = useState<unknown>(null)
  const [saving, setSaving] = useState(false)
  const [deleteTarget, setDeleteTarget] = useState<InventoryLockerSummary | null>(null)
  const [deleting, setDeleting] = useState(false)

  const mainLocker = lockers.find((locker) => locker.is_main)
  const totalUnits = lockers.reduce((sum, locker) => sum + locker.total_units, 0)
  const totalValue = lockers.reduce((sum, locker) => sum + locker.total_value_cents, 0)

  const openCreate = () => {
    setDraftError(null)
    setDraft({
      id: null,
      name: '',
      icon: 'box',
      color: LOCKER_COLORS[4] ?? '#a34d7a',
    })
  }

  const openEdit = (locker: InventoryLockerSummary) => {
    setDraftError(null)
    setDraft({ id: locker.id, name: locker.name, icon: locker.icon, color: locker.color })
  }

  const saveDraft = async () => {
    if (!draft || saving) {
      return
    }
    const name = draft.name.trim()
    if (!name) {
      setDraftError(new Error('Give the locker a name.'))
      return
    }
    setSaving(true)
    setDraftError(null)
    try {
      if (draft.id) {
        await inventoryApi.updateLocker(draft.id, {
          name,
          icon: draft.icon,
          color: draft.color,
        })
        toast.success(`Updated locker “${name}”.`, 'Locker saved')
      } else {
        const response = await inventoryApi.createLocker({
          name,
          icon: draft.icon,
          color: draft.color,
        })
        toast.success(`Created locker “${name}”.`, 'Locker saved')
        if (response.locker?.id) {
          onSelect(response.locker.id)
        }
      }
      invalidateInventoryState(queryClient)
      setDraft(null)
    } catch (error) {
      setDraftError(error)
      toast.error(
        isApiError(error) ? `${error.code}: ${error.message}` : errorMessage(error),
        'Could not save locker',
      )
    } finally {
      setSaving(false)
    }
  }

  const confirmDelete = async () => {
    if (!deleteTarget || deleting) {
      return
    }
    setDeleting(true)
    try {
      const response = await inventoryApi.deleteLocker(deleteTarget.id)
      toast.success(
        `Moved ${response.moved_instances} instance(s) and ${response.moved_stacks} stack(s) to Main Shelf${response.disabled_rules > 0 ? ` · disabled ${response.disabled_rules} rule(s)` : ''}.`,
        'Locker deleted',
      )
      if (activeLockerId === deleteTarget.id) {
        onSelect('')
      }
      invalidateInventoryState(queryClient)
      setDeleteTarget(null)
    } catch (error) {
      toast.error(
        isApiError(error) ? `${error.code}: ${error.message}` : errorMessage(error),
        'Could not delete locker',
      )
    } finally {
      setDeleting(false)
    }
  }

  return (
    <aside aria-label="Lockers" className="space-y-3">
      <div className="panel-surface p-3">
        <div className="mb-2 flex items-center justify-between">
          <h2 className="micro-label flex items-center gap-1.5 text-text2">
            <Lock className="size-3.5 text-lavender" aria-hidden /> Storage
          </h2>
          <button
            type="button"
            onClick={openCreate}
            className="inline-flex items-center gap-1 rounded-lg border border-lavender/30 px-2 py-1 text-[11px] font-semibold text-lavender transition-colors hover:bg-lavender/10"
          >
            <Plus className="size-3" aria-hidden /> New
          </button>
        </div>
        <p className="mb-2 text-[10px] leading-relaxed text-text3">
          Storage lockers organize inventory with live counts and value — they never block selling, listing or crafting.
        </p>
        <ul className="space-y-1">
          <li>
            <button
              type="button"
              onClick={() => onSelect('')}
              aria-pressed={activeLockerId === ''}
              className={cn(
                'flex w-full items-center gap-2 rounded-control border px-2.5 py-2 text-left transition-colors',
                activeLockerId === ''
                  ? 'border-lavender/40 bg-lavender/10 text-lavender'
                  : 'border-transparent text-text2 hover:border-line hover:bg-white/4 hover:text-text',
              )}
            >
              <span className="flex size-7 shrink-0 items-center justify-center rounded-lg border border-line bg-raised">
                <Lock className="size-3.5" aria-hidden />
              </span>
              <span className="min-w-0 flex-1">
                <span className="block truncate text-xs font-semibold">All Items</span>
                <span className="num block text-[10px] text-text3">
                  {totalUnits} units · {formatUsd(totalValue)}
                </span>
              </span>
            </button>
          </li>
          {lockers.map((locker) => {
            const active = activeLockerId === locker.id
            return (
              <li key={locker.id}>
                <div
                  className={cn(
                    'group flex items-center gap-1 rounded-control border transition-colors',
                    active
                      ? 'border-lavender/40 bg-lavender/10'
                      : 'border-transparent hover:border-line hover:bg-white/4',
                  )}
                >
                  <button
                    type="button"
                    onClick={() => onSelect(locker.id)}
                    aria-pressed={active}
                    className={cn(
                      'flex min-w-0 flex-1 items-center gap-2 px-2.5 py-2 text-left',
                      active ? 'text-lavender' : 'text-text2 hover:text-text',
                    )}
                  >
                    <span
                      className="flex size-7 shrink-0 items-center justify-center rounded-lg border"
                      style={{
                        borderColor: `${locker.color}66`,
                        backgroundColor: `${locker.color}22`,
                        color: locker.color,
                      }}
                    >
                      <LockerIcon icon={locker.icon} className="size-3.5" />
                    </span>
                    <span className="min-w-0 flex-1">
                      <span className="flex items-center gap-1.5">
                        <span className="truncate text-xs font-semibold">{locker.name}</span>
                        {locker.is_main && (
                          <span className="rounded border border-line px-1 text-[9px] text-text3 uppercase">
                            Main
                          </span>
                        )}
                      </span>
                      <span className="num block text-[10px] text-text3">
                        {locker.total_units} units · {formatUsd(locker.total_value_cents)}
                      </span>
                    </span>
                  </button>
                  <div className="flex shrink-0 items-center pr-1 opacity-70 transition-opacity group-hover:opacity-100 group-focus-within:opacity-100">
                    <button
                      type="button"
                      onClick={() => openEdit(locker)}
                      aria-label={`Rename or recolor locker ${locker.name}`}
                      title="Edit locker"
                      className="flex size-7 items-center justify-center rounded-lg text-text3 hover:bg-white/8 hover:text-text"
                    >
                      <Pencil className="size-3.5" />
                    </button>
                    {!locker.is_main && (
                      <button
                        type="button"
                        onClick={() => setDeleteTarget(locker)}
                        aria-label={`Delete locker ${locker.name}`}
                        title="Delete locker (items move to Main Shelf)"
                        className="flex size-7 items-center justify-center rounded-lg text-text3 hover:bg-loss/12 hover:text-loss"
                      >
                        <Trash2 className="size-3.5" />
                      </button>
                    )}
                  </div>
                </div>
              </li>
            )
          })}
        </ul>
        {lockers.length === 0 && (
          <p className="text-[11px] text-text3">Loading lockers…</p>
        )}
        {mainLocker && (
          <p className="mt-2 border-t border-line pt-2 text-[10px] text-text3">
            Main Shelf: <span className="text-text2">{mainLocker.name}</span>
          </p>
        )}
      </div>

      <LockerFormModal
        draft={draft}
        saving={saving}
        error={draftError}
        onChange={setDraft}
        onClose={() => setDraft(null)}
        onSave={() => void saveDraft()}
      />

      <ConfirmDialog
        open={deleteTarget != null}
        onClose={() => setDeleteTarget(null)}
        onConfirm={() => void confirmDelete()}
        title={`Delete “${deleteTarget?.name ?? 'locker'}”?`}
        description="Everything inside moves to Main Shelf and any auto-file rules targeting this locker are disabled. Ownership, locks and valuation are unchanged."
        confirmLabel="Delete locker"
        variant="danger"
        loading={deleting}
      />
    </aside>
  )
}

function LockerFormModal({
  draft,
  saving,
  error,
  onChange,
  onClose,
  onSave,
}: {
  draft: LockerDraft | null
  saving: boolean
  error: unknown
  onChange: (draft: LockerDraft) => void
  onClose: () => void
  onSave: () => void
}) {
  if (!draft) {
    return null
  }
  const editing = draft.id != null
  return (
    <Modal
      open
      onClose={onClose}
      title={editing ? 'Edit locker' : 'New locker'}
      description="Pick a name, icon and accent color. Up to 12 lockers per profile."
      size="sm"
      footer={
        <>
          <Button variant="ghost" onClick={onClose} disabled={saving}>
            Cancel
          </Button>
          <Button variant="primary" onClick={onSave} loading={saving} disabled={!draft.name.trim()}>
            {editing ? 'Save locker' : 'Create locker'}
          </Button>
        </>
      }
    >
      <div className="space-y-4">
        {error != null && <InlineError error={error} />}
        <label className="block">
          <span className="mb-1 block text-[11px] font-medium text-text2">Locker name</span>
          <input
            type="text"
            value={draft.name}
            maxLength={40}
            onChange={(event) => onChange({ ...draft, name: event.target.value })}
            placeholder="e.g. Trade-Up Inputs"
            aria-label="Locker name"
            className="h-10 w-full rounded-control border border-line bg-bg/70 px-3 text-sm text-text outline-none focus:border-lavender/55"
          />
        </label>

        <div>
          <span className="mb-1.5 block text-[11px] font-medium text-text2">Icon</span>
          <div className="grid grid-cols-6 gap-1.5" role="group" aria-label="Locker icon">
            {LOCKER_ICON_OPTIONS.map((option) => {
              const active = draft.icon === option.value
              return (
                <button
                  key={option.value}
                  type="button"
                  aria-label={option.label}
                  aria-pressed={active}
                  title={option.label}
                  onClick={() => onChange({ ...draft, icon: option.value })}
                  className={cn(
                    'flex h-9 items-center justify-center rounded-control border transition-colors',
                    active
                      ? 'border-lavender/50 bg-lavender/12 text-lavender'
                      : 'border-line bg-bg/50 text-text3 hover:border-line-strong hover:text-text',
                  )}
                >
                  <option.icon className="size-4" aria-hidden />
                </button>
              )
            })}
          </div>
        </div>

        <div>
          <span className="mb-1.5 block text-[11px] font-medium text-text2">Accent color</span>
          <div className="flex flex-wrap items-center gap-1.5" role="group" aria-label="Locker color">
            {LOCKER_COLORS.map((color) => {
              const active = draft.color.toLowerCase() === color.toLowerCase()
              return (
                <button
                  key={color}
                  type="button"
                  aria-label={`Color ${color}`}
                  aria-pressed={active}
                  onClick={() => onChange({ ...draft, color })}
                  className={cn(
                    'size-7 rounded-full border-2 transition-transform hover:scale-105',
                    active ? 'border-white' : 'border-transparent',
                  )}
                  style={{ backgroundColor: color }}
                />
              )
            })}
            <label className="ml-1 inline-flex items-center gap-1.5 text-[10px] text-text3">
              <input
                type="color"
                value={draft.color}
                aria-label="Custom locker color"
                onChange={(event) => onChange({ ...draft, color: event.target.value })}
                className="h-7 w-8 cursor-pointer rounded border border-line bg-transparent p-0"
              />
              Custom
            </label>
          </div>
        </div>

        <div className="flex items-center gap-2 rounded-control border border-line bg-bg/40 px-3 py-2">
          <span
            className="flex size-8 items-center justify-center rounded-lg border"
            style={{
              borderColor: `${draft.color}66`,
              backgroundColor: `${draft.color}22`,
              color: draft.color,
            }}
          >
            <LockerIcon icon={draft.icon} className="size-4" />
          </span>
          <span className="text-xs text-text2">{draft.name.trim() || 'Locker preview'}</span>
        </div>
      </div>
    </Modal>
  )
}
