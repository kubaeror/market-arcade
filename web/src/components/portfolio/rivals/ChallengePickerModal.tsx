import { useState } from 'react'
import { Swords } from 'lucide-react'

import { cn } from '../../../lib/cn'
import type { RivalChallengeTemplateView } from '../../../api/types'
import { humanizeKey } from '../../../lib/format'
import { Badge } from '../../ui/Badge'
import { Button } from '../../ui/Button'
import { Modal } from '../../ui/Modal'

export function ChallengePickerModal({
  rivalId,
  rivalName,
  templates,
  pending,
  onClose,
  onOffer,
}: {
  rivalId: string | null
  rivalName: string
  templates: RivalChallengeTemplateView[]
  pending: boolean
  onClose: () => void
  onOffer: (rivalId: string, templateId: string) => void
}) {
  const [templateId, setTemplateId] = useState<string | null>(null)
  return (
    <Modal
      open={Boolean(rivalId)}
      onClose={onClose}
      title={`Challenge ${rivalName}`}
      description="Pick a 7-day contest template. No entry fee; sponsored rewards are paid on a verified claim. Declining is always allowed."
      size="md"
      footer={
        <>
          <Button variant="ghost" onClick={onClose} disabled={pending}>
            Cancel
          </Button>
          <Button
            variant="primary"
            onClick={() => {
              if (rivalId && templateId) {
                onOffer(rivalId, templateId)
              }
            }}
            disabled={!templateId || pending}
            loading={pending}
            leftIcon={<Swords className="size-4" />}
          >
            Send challenge
          </Button>
        </>
      }
    >
      <div className="space-y-2">
        {templates.map((template) => {
          const selected = template.id === templateId
          return (
            <button
              key={template.id}
              type="button"
              onClick={() => setTemplateId(template.id)}
              aria-pressed={selected}
              className={cn(
                'w-full rounded-card border p-3 text-left transition-colors',
                selected
                  ? 'border-lavender/50 bg-lavender/[0.06]'
                  : 'border-line bg-bg/35 hover:border-line-strong',
              )}
            >
              <div className="flex flex-wrap items-center justify-between gap-2">
                <p className="font-display text-xs font-semibold text-text">{template.name}</p>
                <div className="flex items-center gap-1.5">
                  <Badge tone="neutral">{template.duration_days}d</Badge>
                  <Badge tone="lavender">{humanizeKey(template.objective_kind)}</Badge>
                </div>
              </div>
              <p className="mt-1 text-[11px] leading-relaxed text-text2">{template.description}</p>
              <p className="mt-1 text-[10px] text-text3">
                Target {template.target_count} · sponsor {template.sponsor || 'House'}
              </p>
            </button>
          )
        })}
        {templates.length === 0 && (
          <p className="rounded-card border border-dashed border-line px-3 py-5 text-center text-xs text-text3">
            No challenge templates are configured in this world.
          </p>
        )}
      </div>
    </Modal>
  )
}
