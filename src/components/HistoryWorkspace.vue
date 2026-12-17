<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from 'vue';
import { ArrowLeft, RefreshCw } from 'lucide-vue-next';
import { TdButton, TdModal, TdSelect } from '@topdata-software-gmbh/ui-kit-web-vue3';
import { t } from '../lib/i18n';
import {
  displayCommitMessage,
  displayShortHash,
  formatExactTime,
  formatRelativeTime,
  historyErrorLabelKey,
  historyRepoDisplayName,
  historyScopeName,
  isEditableHistoryTarget,
} from '../lib/history';
import { useHistoryStore } from '../stores/historyStore';
import { useRepoStore } from '../stores/repoStore';
import type { HistoryScope } from '../types/domain';
import HistoryDetailPane from './history/HistoryDetailPane.vue';
import HistoryList from './history/HistoryList.vue';
import ReviewNotice from './reviews/ReviewNotice.vue';

const historyStore = useHistoryStore();
const repoStore = useRepoStore();

const narrow = ref(false);
const narrowDetailOpen = ref(false);

const activeScopeLabel = computed(() =>
  historyScopeName(historyStore.scope, repoStore.config.groups, historyStore.sources),
);
const workspaceLabel = computed(() =>
  t('history.workspace.label', { scope: activeScopeLabel.value }),
);

const scopeValue = computed(() => {
  switch (historyStore.scope.kind) {
    case 'repo':
      return `repo:${historyStore.scope.repoKey}`;
    case 'group':
      return `group:${historyStore.scope.groupId}`;
    default:
      return 'all';
  }
});

const scopeOptions = computed<Array<{ value: string; label: string }>>(() => {
  const options: Array<{ value: string; label: string }> = [
    { value: 'all', label: t('history.scope.all') },
  ];
  const seen = new Set(['all']);
  for (const group of repoStore.config.groups) {
    const value = `group:${group.id}`;
    if (seen.has(value)) continue;
    seen.add(value);
    options.push({
      value,
      label: t('history.scope.optionGroup', { name: group.name }),
    });
  }
  const repoKeys: string[] = [];
  if (historyStore.originRepoKey) repoKeys.push(historyStore.originRepoKey);
  if (historyStore.scope.kind === 'repo') repoKeys.push(historyStore.scope.repoKey);
  for (const key of repoKeys) {
    const value = `repo:${key}`;
    if (seen.has(value)) continue;
    seen.add(value);
    options.push({
      value,
      label: t('history.scope.optionRepo', {
        name: historyRepoDisplayName(key, historyStore.sources),
      }),
    });
  }
  return options;
});

const partialNoticeVisible = computed(
  () =>
    !historyStore.listError &&
    historyStore.partialNotice !== null &&
    !(historyStore.scope.kind === 'repo' && historyStore.entries.length === 0),
);
const errorText = computed(() =>
  t(historyErrorLabelKey(historyStore.listError?.trim() ?? null)),
);

const selectedAnnouncement = computed(() => {
  const entry = historyStore.selectedEntry;
  if (!entry) return '';
  const repo =
    historyStore.displaySources.get(entry.repoKey)?.label ?? entry.repoName;
  return t('history.announce.selected', {
    message: displayCommitMessage(entry.message),
    repo,
    time: `${formatRelativeTime(entry.timestamp)}, ${formatExactTime(entry.timestamp)}`,
    hash: displayShortHash(entry),
  });
});

const emptyAnnouncement = computed(() => {
  const state = historyStore.emptyState;
  if (
    !state ||
    historyStore.entries.length > 0 ||
    historyStore.loadingList ||
    historyStore.listError
  ) {
    return '';
  }
  return `${t(state.titleKey, state.params)} ${t(state.textKey, state.params)}`;
});

const liveAnnouncement = computed(() => {
  const parts: string[] = [
    t('history.announce.scope', { scope: activeScopeLabel.value }),
  ];
  if (historyStore.loadingList) parts.push(t('history.loading'));
  if (historyStore.loadingMore) parts.push(t('history.loadingMore'));
  if (selectedAnnouncement.value) parts.push(selectedAnnouncement.value);
  if (historyStore.loadingDetail && historyStore.selectedComparison === null) {
    parts.push(t('history.detail.loading'));
  }
  if (emptyAnnouncement.value) parts.push(emptyAnnouncement.value);
  if (historyStore.stale) {
    parts.push(`${t('history.stale.title')} ${t('history.stale.text')}`);
  }
  if (historyStore.historyChanged) {
    parts.push(`${t('history.changed.title')} ${t('history.changed.text')}`);
  }
  const partial = historyStore.partialNotice;
  if (partial) {
    parts.push(
      `${t(partial.titleKey)} ${t(partial.textKey, { names: partial.names.join(', ') })}`,
    );
  }
  return parts.join(' ');
});

function parseScopeValue(value: string): HistoryScope | null {
  if (value === 'all') return { kind: 'all' };
  if (value.startsWith('group:')) {
    return { kind: 'group', groupId: value.slice('group:'.length) };
  }
  if (value.startsWith('repo:')) {
    return { kind: 'repo', repoKey: value.slice('repo:'.length) };
  }
  return null;
}

function onScopeChange(value: string): void {
  const nextScope = parseScopeValue(value);
  if (!nextScope) return;
  narrowDetailOpen.value = false;
  void historyStore.changeScope(nextScope);
}

function isFilterSelected(groupId: string): boolean {
  return historyStore.groupFilterIds.includes(groupId);
}

function onEntryActivated(): void {
  if (narrow.value) narrowDetailOpen.value = true;
}

function updateNarrow(): void {
  narrow.value = typeof window !== 'undefined' && window.innerWidth < 768;
}

function closeWorkspace(): void {
  if (!historyStore.open) return;
  historyStore.close();
}

function onDocumentKeydown(event: KeyboardEvent): void {
  if (!historyStore.open || event.key !== 'Escape') return;
  if (isEditableHistoryTarget(event.target)) return;
  event.preventDefault();
  closeWorkspace();
}

watch(
  () => historyStore.open,
  async (isOpen, wasOpen) => {
    if (isOpen) {
      updateNarrow();
      narrowDetailOpen.value = false;
      return;
    }
    if (wasOpen) {
      narrowDetailOpen.value = false;
      await nextTick();
      historyStore.restoreOpenerFocus();
    }
  },
);

watch(
  () => historyStore.scope,
  () => {
    narrowDetailOpen.value = false;
  },
);

watch(
  () => historyStore.groupFilterIds,
  () => {
    narrowDetailOpen.value = false;
  },
);

watch(
  () => historyStore.selectedEntryKey,
  (key) => {
    if (!key) narrowDetailOpen.value = false;
  },
);

onMounted(() => {
  updateNarrow();
  window.addEventListener('resize', updateNarrow);
  document.addEventListener('keydown', onDocumentKeydown);
});

onUnmounted(() => {
  window.removeEventListener('resize', updateNarrow);
  document.removeEventListener('keydown', onDocumentKeydown);
});
</script>

<template>
  <TdModal
    :open="historyStore.open"
    size="full"
    :show-close="false"
    :close-on-escape="false"
    :aria-label="workspaceLabel"
    @close="closeWorkspace"
  >
    <template #header>
      <div class="flex min-w-0 flex-1 flex-wrap items-center justify-between gap-2">
        <div class="min-w-0">
          <p class="text-[11px] font-medium uppercase tracking-wide text-fg-muted">
            {{ t('history.title') }}
          </p>
          <h2 class="truncate text-base font-semibold text-fg">{{ activeScopeLabel }}</h2>
        </div>
        <TdSelect
          :model-value="scopeValue"
          :options="scopeOptions"
          size="sm"
          :aria-label="t('history.scope.switcherLabel')"
          @update:model-value="onScopeChange"
        />
      </div>
    </template>

    <div class="flex h-full min-h-[24rem] flex-col gap-3">
      <div
        v-if="historyStore.scope.kind === 'all' && repoStore.config.groups.length > 0"
        class="flex flex-wrap items-center gap-2"
        role="group"
        :aria-label="t('history.filter.label')"
      >
        <button
          v-for="group in repoStore.config.groups"
          :key="group.id"
          type="button"
          :aria-pressed="isFilterSelected(group.id)"
          :aria-label="t('history.filter.chip', { name: group.name })"
          class="rounded-full border px-2.5 py-1 text-xs transition-colors focus-visible:outline focus-visible:outline-2 focus-visible:outline-primary"
          :class="
            isFilterSelected(group.id)
              ? 'border-primary bg-primary text-on-primary'
              : 'border-border bg-surface text-fg-muted hover:bg-surface-hover'
          "
          @click="historyStore.toggleGroupFilter(group.id)"
        >
          {{ group.name }}
        </button>
        <TdButton
          v-if="historyStore.groupFilterIds.length > 0"
          size="sm"
          variant="ghost"
          @click="historyStore.clearGroupFilters()"
        >
          {{ t('history.filter.clear') }}
        </TdButton>
      </div>

      <ReviewNotice
        v-if="historyStore.listError"
        :title="errorText"
        tone="warning"
      >
        <div class="mt-3 flex flex-wrap items-center justify-center gap-2">
          <TdButton size="sm" variant="secondary" @click="historyStore.retryList()">
            {{ t('history.retry') }}
          </TdButton>
          <TdButton size="sm" variant="ghost" @click="closeWorkspace">
            {{ t('history.closeAction') }}
          </TdButton>
        </div>
      </ReviewNotice>

      <ReviewNotice
        v-if="partialNoticeVisible && historyStore.partialNotice"
        :title="t(historyStore.partialNotice.titleKey)"
        :message="
          t(historyStore.partialNotice.textKey, {
            names: historyStore.partialNotice.names.join(', '),
          })
        "
        tone="warning"
      >
        <div class="mt-3 flex justify-center">
          <TdButton size="sm" variant="secondary" @click="historyStore.refresh()">
            {{ t('history.refresh') }}
          </TdButton>
        </div>
      </ReviewNotice>

      <div
        v-if="historyStore.stale"
        class="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-border bg-warning-soft px-3 py-2"
        role="status"
        aria-live="polite"
      >
        <div class="min-w-0">
          <p class="text-xs font-medium text-warning-fg">{{ t('history.stale.title') }}</p>
          <p class="text-[11px] text-warning-fg">{{ t('history.stale.text') }}</p>
        </div>
        <TdButton variant="secondary" size="sm" @click="historyStore.refresh()">
          <template #icon-left><RefreshCw /></template>
          {{ t('history.refresh') }}
        </TdButton>
      </div>

      <div
        v-if="historyStore.historyChanged"
        class="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-border bg-surface px-3 py-2"
        role="status"
        aria-live="polite"
      >
        <div class="min-w-0">
          <p class="text-xs font-medium text-fg">{{ t('history.changed.title') }}</p>
          <p class="text-[11px] text-fg-muted">{{ t('history.changed.text') }}</p>
        </div>
        <TdButton variant="secondary" size="sm" @click="historyStore.refresh()">
          <template #icon-left><RefreshCw /></template>
          {{ t('history.refresh') }}
        </TdButton>
      </div>

      <p class="sr-only" role="status" aria-live="polite">{{ liveAnnouncement }}</p>

      <div
        v-if="!narrow"
        class="grid min-h-0 flex-1 grid-cols-[minmax(18rem,26rem)_1fr] gap-4"
      >
        <HistoryList :show-notices="false" @entry-activated="onEntryActivated" />
        <HistoryDetailPane />
      </div>

      <template v-else>
        <div v-if="narrowDetailOpen" class="flex min-h-0 flex-1 flex-col gap-3">
          <div>
            <TdButton
              size="sm"
              variant="secondary"
              @click="narrowDetailOpen = false"
            >
              <template #icon-left><ArrowLeft /></template>
              {{ t('history.detail.back') }}
            </TdButton>
          </div>
          <HistoryDetailPane />
        </div>
        <HistoryList v-else :show-notices="false" @entry-activated="onEntryActivated" />
      </template>
    </div>

    <template #footer>
      <TdButton variant="primary" @click="closeWorkspace">
        {{ t('history.close') }}
      </TdButton>
    </template>
  </TdModal>
</template>
