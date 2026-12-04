<script setup lang="ts">
import { computed } from 'vue';
import { t } from '../lib/i18n';
import { machineDisplayName, machineStateCopyKey } from '../lib/machines';
import type { MachineState, Repository } from '../types/domain';

const props = withDefaults(
  defineProps<{
    repo?: Repository;
    machineName?: string | null;
    machineState?: MachineState | null;
    compact?: boolean;
  }>(),
  { repo: undefined, machineName: null, machineState: null, compact: false },
);

const name = computed(() =>
  machineDisplayName(
    { machine: props.repo?.machine ?? props.machineName ?? null },
    t('machines.thisComputer'),
  ),
);

const isLocal = computed(() => !(props.repo?.machine ?? props.machineName ?? null));

const stateLabel = computed(() => {
  if (isLocal.value || !props.machineState) return '';
  return t(machineStateCopyKey(props.machineState.state, props.machineState.reason));
});

const dotClass = computed(() => {
  if (isLocal.value || !props.machineState) return 'bg-fg-dim';
  if (props.machineState.state === 'upToDate') return 'bg-success';
  if (props.machineState.state === 'needsLogin') return 'bg-warning';
  return 'bg-error';
});
</script>

<template>
  <span
    class="inline-flex min-w-0 items-center gap-1.5 rounded-full border border-border bg-surface-raised px-2 py-0.5 text-[10px] text-fg-muted"
    :title="stateLabel || name"
    data-testid="machine-badge"
  >
    <span class="h-1.5 w-1.5 shrink-0 rounded-full" :class="dotClass" aria-hidden="true"></span>
    <span class="truncate" :class="compact ? 'max-w-24' : 'max-w-40'">{{ name }}</span>
    <span v-if="!compact && stateLabel" class="truncate text-fg-dim">· {{ stateLabel }}</span>
  </span>
</template>
