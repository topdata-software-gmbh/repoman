<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import { Plus, RefreshCw, Search, Trash2 } from 'lucide-vue-next';
import {
  TdButton,
  TdFormField,
  TdInput,
  TdModal,
  TdSpinner,
} from '@topdata-software-gmbh/ui-kit-web-vue3';
import { t } from '../lib/i18n';
import {
  machineReasonActionKey,
  machineStateCopyKey,
  retryCountdown,
} from '../lib/machines';
import { useRepoStore } from '../stores/repoStore';
import type { Machine } from '../types/domain';

const store = useRepoStore();

const editingId = ref<string | null>(null);
const formOpen = ref(false);
const name = ref('');
const target = ref('');
const connectCommand = ref('');
const submitting = ref(false);
const error = ref('');
const probingId = ref<string | null>(null);
const confirmingId = ref<string | null>(null);

watch(
  () => store.machinesModalOpen,
  (open) => {
    if (open) {
      formOpen.value = false;
      editingId.value = null;
      error.value = '';
      confirmingId.value = null;
      void store.loadMachines();
    }
  },
);

const machines = computed(() => store.machines);

function stateFor(machine: Machine) {
  return (
    store.machineStates.get(machine.id) ?? {
      state: machine.lastState,
      reason: machine.lastReason,
      lastCheckedAt: machine.lastCheckedAt,
      lastOkAt: machine.lastOkAt,
      nextRetryAt: null,
      checksSlowed: false,
    }
  );
}

function stateLabel(machine: Machine): string {
  const state = stateFor(machine);
  return t(machineStateCopyKey(state.state, state.reason));
}

function lastChecked(machine: Machine): string {
  const at = stateFor(machine).lastCheckedAt;
  if (!at) return t('machineState.never');
  return new Date(at).toLocaleString();
}

function nextAction(machine: Machine): string {
  const state = stateFor(machine);
  const key = state.reason === 'authRequired' || state.reason === 'hostKeyUnknown'
    ? 'machineState.action.signIn'
    : machineReasonActionKey(state.reason);
  return t(key, { target: machine.target });
}

function retryLabel(machine: Machine): string {
  return retryCountdown(stateFor(machine).nextRetryAt);
}

function hasMachineScanPath(machineId: string): boolean {
  return store.config.scanPaths.some(
    (scanPath) => scanPath.machineId === machineId && scanPath.enabled,
  );
}

function startAdd(): void {
  editingId.value = null;
  name.value = '';
  target.value = '';
  connectCommand.value = '';
  error.value = '';
  formOpen.value = true;
}

function startEdit(machine: Machine): void {
  editingId.value = machine.id;
  name.value = machine.name;
  target.value = machine.target;
  connectCommand.value = machine.connectCommand ?? '';
  error.value = '';
  formOpen.value = true;
}

async function submit(): Promise<void> {
  if (submitting.value) return;
  if (!name.value.trim() || !target.value.trim()) return;
  submitting.value = true;
  error.value = '';
  try {
    const command = connectCommand.value.trim() || null;
    const ok = editingId.value
      ? await store.updateMachine(editingId.value, name.value, target.value, command)
      : await store.addMachine(name.value, target.value, command);
    if (ok) {
      formOpen.value = false;
      editingId.value = null;
    } else {
      error.value = t('machines.invalidTarget');
    }
  } finally {
    submitting.value = false;
  }
}

async function check(machine: Machine): Promise<void> {
  probingId.value = machine.id;
  try {
    await store.checkMachine(machine.id);
  } finally {
    probingId.value = null;
  }
}

async function search(machine: Machine): Promise<void> {
  probingId.value = machine.id;
  try {
    await store.discoverMachineRepositories(machine.id);
  } finally {
    probingId.value = null;
  }
}

async function remove(machine: Machine): Promise<void> {
  if (confirmingId.value !== machine.id) {
    confirmingId.value = machine.id;
    return;
  }
  confirmingId.value = null;
  await store.removeMachine(machine.id);
}

function close(open: boolean): void {
  if (!open) store.closeMachinesModal();
}
</script>

<template>
  <TdModal :open="store.machinesModalOpen" :title="t('machines.title')" @update:open="close">
    <div class="space-y-4">
      <p class="text-xs text-fg-muted">{{ t('machines.addHint') }}</p>

      <ul class="space-y-2" data-testid="machines-list">
        <li
          class="flex items-center justify-between gap-3 rounded-xl border border-border bg-canvas px-3 py-2"
        >
          <div class="min-w-0">
            <p class="truncate text-sm font-medium text-fg">{{ t('machines.thisComputer') }}</p>
            <p class="text-[11px] text-fg-muted">{{ t('freshness.updatedAutomatically') }}</p>
          </div>
        </li>

        <li
          v-for="machine in machines"
          :key="machine.id"
          class="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-border bg-canvas px-3 py-2"
          data-testid="machine-row"
        >
          <div class="min-w-0">
            <p class="truncate text-sm font-medium text-fg">{{ machine.name }}</p>
            <p class="truncate text-[11px] text-fg-muted">{{ machine.target }}</p>
            <p class="text-[11px] text-fg-muted">
              {{ stateLabel(machine) }} · {{ t('machineState.lastChecked', { time: lastChecked(machine) }) }}
            </p>
            <p v-if="stateFor(machine).checksSlowed" class="text-[11px] text-warning-fg">
              {{ t('machineState.checksSlowed') }}
            </p>
            <p v-if="stateFor(machine).state !== 'upToDate'" class="text-[11px] text-fg-muted">
              {{ nextAction(machine) }}
            </p>
            <p v-if="retryLabel(machine)" class="text-[11px] text-fg-dim">
              {{ t('machineState.retryIn', { time: retryLabel(machine) }) }}
            </p>
          </div>

          <div class="flex items-center gap-1">
            <TdButton variant="ghost" size="sm" :title="t('machines.checkNow')" @click="check(machine)">
              <template #icon-left>
                <TdSpinner v-if="probingId === machine.id" size="sm" />
                <RefreshCw v-else class="h-3.5 w-3.5" />
              </template>
            </TdButton>
            <TdButton
              v-if="hasMachineScanPath(machine.id)"
              variant="ghost"
              size="sm"
              :title="t('machines.searchThisComputer')"
              @click="search(machine)"
            >
              <template #icon-left><Search class="h-3.5 w-3.5" /></template>
            </TdButton>
            <TdButton variant="ghost" size="sm" :title="t('machines.edit')" @click="startEdit(machine)">
              {{ t('machines.edit') }}
            </TdButton>
            <TdButton
              variant="ghost"
              size="sm"
              class="text-error-fg"
              :title="t('machines.remove')"
              @click="remove(machine)"
            >
              <template #icon-left><Trash2 class="h-3.5 w-3.5" /></template>
              <span v-if="confirmingId === machine.id">{{ t('machines.remove') }}?</span>
            </TdButton>
          </div>
        </li>
      </ul>

      <p v-if="machines.length === 0" class="text-sm text-fg-muted">
        {{ t('machines.none') }} — {{ t('machines.noneHint') }}
      </p>

      <form v-if="formOpen" class="space-y-3 rounded-xl border border-border bg-canvas p-3" @submit.prevent="submit">
        <TdFormField :label="t('machines.name')" :hint="t('machines.nameHint')" required>
          <TdInput v-model="name" type="text" spellcheck="false" data-autofocus />
        </TdFormField>
        <TdFormField :label="t('machines.target')" :hint="t('machines.targetHint')" required>
          <TdInput v-model="target" type="text" spellcheck="false" />
        </TdFormField>
        <TdFormField :label="t('machines.connectCommand')" :hint="t('machines.connectHint')">
          <TdInput v-model="connectCommand" type="text" spellcheck="false" />
        </TdFormField>
        <p v-if="error" class="text-xs text-error-fg" role="alert">{{ error }}</p>
        <div class="flex justify-end gap-2">
          <TdButton variant="ghost" size="sm" @click="formOpen = false">{{ t('common.cancel') }}</TdButton>
          <TdButton
            variant="primary"
            size="sm"
            type="submit"
            :disabled="submitting || !name.trim() || !target.trim()"
            :loading="submitting"
          >
            {{ submitting ? t('machines.probing') : t('common.continue') }}
          </TdButton>
        </div>
      </form>

      <div class="flex justify-between">
        <TdButton v-if="!formOpen" variant="secondary" size="sm" @click="startAdd">
          <template #icon-left><Plus class="h-3.5 w-3.5" /></template>
          {{ t('machines.add') }}
        </TdButton>
        <TdButton variant="ghost" size="sm" @click="store.closeMachinesModal">
          {{ t('common.cancel') }}
        </TdButton>
      </div>
    </div>
  </TdModal>
</template>
