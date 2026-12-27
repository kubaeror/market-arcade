import { agentStatusLabel, agentStatusTone } from '../../lib/agents'
import { cn } from '../../lib/cn'
import { Badge } from '../ui/Badge'

/** Shared generated-agent lifecycle badge (active/former/retired/bankrupt). */
export function AgentStatusBadge({
  status,
  className,
}: {
  status?: string | null
  className?: string
}) {
  return (
    <Badge tone={agentStatusTone(status)} dot className={cn('px-1.5 py-0 text-micro', className)}>
      {agentStatusLabel(status)}
    </Badge>
  )
}
