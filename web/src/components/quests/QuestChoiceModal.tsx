import { useEffect, useEffectEvent, useMemo, useState } from 'react'
import { AlertTriangle, CheckCircle2, ScrollText } from 'lucide-react'

import type { QuestView } from '../../api/types'
import { cn } from '../../lib/cn'
import { useResetOnChange } from '../../hooks/useResetOnChange'
import { choiceConsequenceHints } from '../../lib/quests'
import { RewardChips } from './QuestRewards'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { Modal } from '../ui/Modal'
import { InlineError } from '../ui/States'
import type { QuestActions } from '../../hooks/useQuestActions'

export function QuestChoiceModal({
  quest,
  open,
  contactNames,
  actions,
  onClose,
}: {
  quest: QuestView | null
  open: boolean
  contactNames: Record<string, string>
  actions: QuestActions
  onClose: () => void
}) {
  const [selected, setSelected] = useState<string | null>(null)
  useResetOnChange(`${quest?.id ?? ''}:${open}`, () => {
    setSelected(null)
  })
  const resetChoose = useEffectEvent(() => {
    actions.choose.reset()
  })
  useEffect(() => {
    resetChoose()
  }, [quest?.id, open])

  const chosenChoice = useMemo(
    () => quest?.choices.find((choice) => choice.id === selected) ?? null,
    [quest, selected],
  )
  const pending = actions.choose.isPending

  if (!quest) {
    return null
  }

  return (
    <Modal
      open={open}
      onClose={() => {
        if (!pending) {
          onClose()
        }
      }}
      title={`Make your choice · ${quest.title}`}
      description="Choices change trust, set story flags and append a permanent entry to The Vault Files journal. They never lock mechanics away."
      size="lg"
      footer={
        <>
          <Button variant="ghost" onClick={onClose} disabled={pending}>
            Cancel
          </Button>
          <Button
            variant="primary"
            loading={pending}
            disabled={!chosenChoice}
            onClick={() => {
              if (chosenChoice) {
                actions.choose.mutate(
                  { quest, choice: chosenChoice.id },
                  { onSuccess: () => onClose() },
                )
              }
            }}
          >
            Confirm choice
          </Button>
        </>
      }
    >
      <div className="space-y-3">
        <div className="rounded-xl border border-line bg-bg/50 p-3 text-[11px] leading-relaxed text-text2">
          {quest.description}
        </div>
        <div className="space-y-2">
          {quest.choices.map((choice) => {
            const hints = choiceConsequenceHints(choice, contactNames)
            const active = selected === choice.id
            return (
              <button
                key={choice.id}
                type="button"
                onClick={() => setSelected(choice.id)}
                aria-pressed={active}
                className={cn(
                  'w-full rounded-xl border p-3 text-left transition-all',
                  active
                    ? 'border-lavender/55 bg-lavender/8 shadow-[0_0_0_1px_rgba(128,108,245,0.18)]'
                    : 'border-line bg-bg/40 hover:border-line-strong hover:bg-white/[0.02]',
                )}
              >
                <div className="flex items-start justify-between gap-2">
                  <p className="font-display text-xs font-semibold text-text">{choice.prompt || choice.id}</p>
                  {active && <Badge tone="lavender">Selected</Badge>}
                </div>
                {choice.journal && (
                  <p className="mt-1.5 flex items-start gap-1.5 text-[11px] leading-relaxed text-text2">
                    <ScrollText className="mt-0.5 size-3.5 shrink-0 text-text3" aria-hidden />
                    <span className="italic">“{choice.journal}”</span>
                  </p>
                )}
                <div className="mt-2 space-y-1">
                  {hints.length === 0 ? (
                    <p className="text-[10px] text-text3">No mechanical side effects — journal entry only.</p>
                  ) : (
                    hints.map((hint) => (
                      <p key={hint} className="flex items-center gap-1.5 text-[11px] text-text2">
                        <CheckCircle2 className="size-3 shrink-0 text-lavender-dim" aria-hidden />
                        {hint}
                      </p>
                    ))
                  )}
                  {choice.effects
                    .filter((effect) => effect.kind === 'reward' && effect.reward)
                    .map((effect, index) => (
                      <RewardChips
                        key={index}
                        rewards={[effect.reward!]}
                        contactNames={contactNames}
                        compact
                        className="pt-1"
                      />
                    ))}
                </div>
              </button>
            )
          })}
          {quest.choices.length === 0 && (
            <p className="flex items-center gap-2 text-xs text-warn">
              <AlertTriangle className="size-4" aria-hidden /> This quest has no coded choices; try refreshing.
            </p>
          )}
        </div>
        {actions.choose.isError && <InlineError error={actions.choose.error} />}
      </div>
    </Modal>
  )
}
