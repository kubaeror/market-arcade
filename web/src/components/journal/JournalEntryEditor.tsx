import { useState } from 'react'
import { Edit3, Lock, Plus, Trash2, X } from 'lucide-react'

import type { TradeJournalAnnotation } from '../../api/types'
import type { JournalEntryView } from '../../lib/journal'
import { useResetOnChange } from '../../hooks/useResetOnChange'
import { formatDateTime, formatUsd } from '../../lib/format'
import { VENUE_LABEL, VENUE_TONE } from '../../lib/news'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { InlineError } from '../ui/States'
import { Modal } from '../ui/Modal'

const TAG_LIMIT = 8
const TAG_LENGTH = 24

export function JournalEntryEditor({
  entry,
  annotation,
  saving,
  deleting,
  onClose,
  onSave,
  onDelete,
}: {
  entry: JournalEntryView | null
  annotation: TradeJournalAnnotation | undefined
  saving: boolean
  deleting: boolean
  onClose: () => void
  onSave: (entryId: string, payload: { tags: string[]; note: string; thesis: string }) => void
  onDelete: (entryId: string) => void
}) {
  const [tags, setTags] = useState<string[]>([])
  const [tagInput, setTagInput] = useState('')
  const [note, setNote] = useState('')
  const [thesis, setThesis] = useState('')
  const [localError, setLocalError] = useState<string | null>(null)

  useResetOnChange(entry?.id, () => {
    if (!entry) return
    setTags(entry.tags)
    setNote(entry.note)
    setThesis(entry.thesis)
    setTagInput('')
    setLocalError(null)
  })

  if (!entry) {
    return null
  }

  const addTag = () => {
    const trimmed = tagInput.trim()
    if (!trimmed) return
    if (trimmed.length > TAG_LENGTH) {
      setLocalError(`Tags must be at most ${TAG_LENGTH} characters.`)
      return
    }
    if (tags.some((tag) => tag.toLowerCase() === trimmed.toLowerCase())) {
      setTagInput('')
      return
    }
    if (tags.length >= TAG_LIMIT) {
      setLocalError(`At most ${TAG_LIMIT} tags per entry.`)
      return
    }
    setTags([...tags, trimmed])
    setTagInput('')
    setLocalError(null)
  }

  const hasAnnotation = Boolean(annotation && (annotation.tags.length > 0 || annotation.note || annotation.thesis))

  return (
    <Modal
      open={Boolean(entry)}
      onClose={onClose}
      size="md"
      title={
        <span className="flex flex-wrap items-center gap-2">
          <Edit3 className="size-4 text-lavender-dim" aria-hidden /> Journal entry
          <Badge tone={VENUE_TONE[entry.venue] ?? 'neutral'} className="text-[9px]">
            {VENUE_LABEL[entry.venue] ?? entry.venue.toUpperCase()}
          </Badge>
        </span>
      }
      description={
        <span className="block text-xs text-text3">
          {entry.summary} · {formatDateTime(entry.atMs)}
          {entry.valueCents != null ? ` · ${formatUsd(entry.valueCents)}` : ''}
        </span>
      }
      footer={
        <>
          {hasAnnotation && (
            <Button
              variant="ghost"
              size="sm"
              onClick={() => onDelete(entry.id)}
              loading={deleting}
              disabled={saving}
              leftIcon={<Trash2 className="size-3.5" />}
              className="mr-auto text-loss hover:bg-loss/10"
            >
              Remove annotation
            </Button>
          )}
          <Button variant="ghost" onClick={onClose} disabled={saving || deleting}>
            Cancel
          </Button>
          <Button
            variant="primary"
            onClick={() => onSave(entry.id, { tags, note, thesis })}
            loading={saving}
            disabled={deleting}
          >
            Save annotation
          </Button>
        </>
      }
    >
      <div className="space-y-4">
        {entry.isPrivate && (
          <p className="flex items-start gap-2 rounded-card border border-line bg-bg/45 px-3 py-2 text-[11px] leading-relaxed text-text3">
            <Lock className="mt-0.5 size-3.5 shrink-0" aria-hidden />
            Private Quiet Desk settlement — details stay in your private history and never appear on
            the public Global Tape or pedigree.
          </p>
        )}

        <div>
          <p className="mb-1.5 text-xs font-medium text-text2">Strategy tags</p>
          <div className="flex flex-wrap gap-1.5">
            {tags.length === 0 && (
              <span className="text-[11px] text-text3">No tags yet — try Flip, Event play, Quiet exit, Craft.</span>
            )}
            {tags.map((tag) => (
              <span
                key={tag}
                className="inline-flex items-center gap-1 rounded-full border border-lavender-dim/30 bg-lavender-dim/10 px-2 py-0.5 text-[11px] text-lavender-dim"
              >
                {tag}
                <button
                  type="button"
                  aria-label={`Remove tag ${tag}`}
                  onClick={() => setTags(tags.filter((value) => value !== tag))}
                  className="rounded p-0.5 hover:text-text"
                >
                  <X className="size-3" />
                </button>
              </span>
            ))}
          </div>
          <div className="mt-2 flex gap-2">
            <input
              type="text"
              value={tagInput}
              onChange={(event) => setTagInput(event.target.value)}
              onKeyDown={(event) => {
                if (event.key === 'Enter') {
                  event.preventDefault()
                  addTag()
                }
              }}
              maxLength={TAG_LENGTH + 8}
              placeholder="Add a tag and press Enter…"
              className="h-9 flex-1 rounded-control border border-line bg-bg/70 px-3 text-xs text-text outline-none placeholder:text-text3 focus:border-lavender-dim/50"
              aria-label="New strategy tag"
            />
            <Button variant="secondary" size="sm" onClick={addTag} leftIcon={<Plus className="size-3.5" />}>
              Add tag
            </Button>
          </div>
          <p className="mt-1 text-[10px] text-text3">
            {tags.length}/{TAG_LIMIT} tags · max {TAG_LENGTH} characters each · duplicates ignored
          </p>
        </div>

        <label className="block">
          <span className="mb-1.5 block text-xs font-medium text-text2">Note</span>
          <textarea
            value={note}
            onChange={(event) => setNote(event.target.value)}
            rows={3}
            maxLength={2000}
            placeholder="What happened on this trade? Execution, timing, mistakes…"
            className="w-full resize-y rounded-control border border-line bg-bg/70 px-3 py-2 text-xs leading-relaxed text-text outline-none placeholder:text-text3 focus:border-lavender-dim/50"
          />
          <span className="num mt-0.5 block text-right text-[10px] text-text3">{note.length}/2000</span>
        </label>

        <label className="block">
          <span className="mb-1.5 block text-xs font-medium text-text2">Thesis</span>
          <textarea
            value={thesis}
            onChange={(event) => setThesis(event.target.value)}
            rows={3}
            maxLength={2000}
            placeholder="Why did you take the position? Catalysts, float, regime, invalidation…"
            className="w-full resize-y rounded-control border border-line bg-bg/70 px-3 py-2 text-xs leading-relaxed text-text outline-none placeholder:text-text3 focus:border-lavender-dim/50"
          />
          <span className="num mt-0.5 block text-right text-[10px] text-text3">{thesis.length}/2000</span>
        </label>

        {localError && <InlineError error={new Error(localError)} />}
        <p className="text-[10px] leading-relaxed text-text3">
          Annotations persist per profile through the trade-journal API (PUT and DELETE
          /api/trade-journal/:entryId). They are cosmetic and never affect balances, valuation or
          league scores.
        </p>
      </div>
    </Modal>
  )
}
