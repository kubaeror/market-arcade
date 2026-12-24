import { ArrowRight, LogOut, Repeat } from 'lucide-react'

import type { ActiveProfileSummary, ProfileSummary } from '../../api/types'
import { difficultyLabel } from '../../lib/enumLabels'
import { formatUsd } from '../../lib/format'
import { Badge } from '../../components/ui/Badge'
import { Button } from '../../components/ui/Button'
import { Modal } from '../../components/ui/Modal'

export function SwitchProfileModal({
  open,
  target,
  active,
  loading,
  errorMessage,
  onClose,
  onConfirm,
}: {
  open: boolean
  target: ProfileSummary | null
  active: ActiveProfileSummary | null
  loading: boolean
  errorMessage?: string | null
  onClose: () => void
  onConfirm: () => void
}) {
  if (!target) {
    return null
  }
  return (
    <Modal
      open={open}
      onClose={onClose}
      title={
        <span className="flex items-center gap-2">
          <Repeat className="size-4 text-lavender" aria-hidden /> Switch profile
        </span>
      }
      description="This world supports one active session at a time. Switching ends the current session and starts the selected profile."
      size="sm"
      footer={
        <>
          <Button variant="ghost" onClick={onClose} disabled={loading}>
            Cancel
          </Button>
          <Button
            variant="primary"
            loading={loading}
            onClick={onConfirm}
            leftIcon={<LogOut className="size-4" />}
          >
            End session &amp; switch
          </Button>
        </>
      }
    >
      <div className="space-y-3">
        <div className="flex items-center justify-between gap-2 rounded-card border border-warn/30 bg-warn/[0.06] px-3 py-2.5">
          <div className="min-w-0">
            <p className="micro-label text-warn">Currently playing</p>
            <div className="mt-1 flex items-center gap-2">
              {active && (
                <span
                  className="flex size-7 shrink-0 items-center justify-center rounded-full text-[10px] font-bold text-white"
                  style={{ backgroundColor: active.avatar.color }}
                  aria-hidden
                >
                  {active.avatar.initials}
                </span>
              )}
              <div className="min-w-0">
                <p className="truncate text-xs font-semibold text-text">
                  {active?.name ?? 'Another profile'}
                </p>
                <p className="text-[10px] text-text3">
                  {active
                    ? `${difficultyLabel(active.difficulty)} difficulty`
                    : 'Active session in this browser'}
                </p>
              </div>
            </div>
          </div>
          <ArrowRight className="size-4 shrink-0 text-text3" aria-hidden />
          <div className="min-w-0 text-right">
            <p className="micro-label text-lavender-dim">Switch to</p>
            <div className="mt-1 flex items-center justify-end gap-2">
              <div className="min-w-0">
                <p className="truncate text-xs font-semibold text-text">{target.name}</p>
                <p className="num text-[10px] text-text3">
                  {formatUsd(target.net_worth_cents)} net worth
                </p>
              </div>
              <span
                className="flex size-7 shrink-0 items-center justify-center rounded-full text-[10px] font-bold text-white"
                style={{ backgroundColor: target.avatar.color }}
                aria-hidden
              >
                {target.avatar.initials}
              </span>
            </div>
          </div>
        </div>

        <ul className="space-y-1.5 text-xs leading-relaxed text-text2">
          <li className="flex gap-2">
            <span className="mt-1.5 size-1 shrink-0 rounded-full bg-lavender" aria-hidden />
            The other session ends immediately; its cookie becomes stale and its browser will return
            to the profile picker.
          </li>
          <li className="flex gap-2">
            <span className="mt-1.5 size-1 shrink-0 rounded-full bg-lavender" aria-hidden />
            <span>
              <span className="text-text">{target.name}</span> starts at x1 with offline catch-up
              from the last clock anchor. If more than a tick elapsed, catch-up runs at x1 before you
              can trade.
            </span>
          </li>
          <li className="flex gap-2">
            <span className="mt-1.5 size-1 shrink-0 rounded-full bg-lavender" aria-hidden />
            Open orders, escrow and inventory stay attached to each profile — nothing is lost.
          </li>
        </ul>

        <div className="flex items-center gap-2 text-[11px] text-text3">
          <Badge tone={target.difficulty === 'hardcore' ? 'loss' : target.difficulty === 'casual' ? 'profit' : 'lavender'}>
            {difficultyLabel(target.difficulty)}
          </Badge>
          <span>Difficulty is permanent for this profile.</span>
        </div>

        {errorMessage && (
          <p role="alert" className="rounded-lg border border-loss/35 bg-loss/8 px-3 py-2 text-xs text-loss">
            {errorMessage}
          </p>
        )}
      </div>
    </Modal>
  )
}
